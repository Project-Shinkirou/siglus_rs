// SPDX-License-Identifier: MPL-2.0
// Adapted from Project-Shinkirou/ethornell-rs 18c7f901e9f05a5719c04bfe1a48f3470d662d24.
//! CoreKit v4 producer. All ordinary calls run in a single dedicated Worker.
//! Renderer attachment and File objects are local to the WASM instance.
#![cfg(target_arch = "wasm32")]
#![deny(unsafe_op_in_unsafe_fn)]
mod engine;
use engine::WebEngine;
use shinki_emu_abi::*;
use std::{cell::RefCell, ffi::c_void, ptr};
use wasm_bindgen::prelude::*;

mod bridge;
static PUMP_API: CooperativePumpV1 = CooperativePumpV1 {
    header: CooperativePumpV1::HEADER,
    advance: Some(advance),
};
static PAUSE_API: SessionPauseV1 = SessionPauseV1 {
    header: SessionPauseV1::HEADER,
    set_paused: Some(set_paused),
};
struct Mount {
    files: js_sys::Array,
}
struct Running {
    pointer: (f32, f32),
    engine: WebEngine,
    id: FrameIdentity,
    size: Extent,
    status: u32,
    time: u64,
    cancellation: CancellationService,
}
thread_local! {
    static MOUNT:RefCell<Option<Mount>>=const{RefCell::new(None)};
    static RUN:RefCell<Option<Box<Running>>>=const{RefCell::new(None)};
}
fn with_session(
    s: Session,
    f: impl FnOnce(&mut Running) -> Result<(), JsValue>,
) -> Result<(), JsValue> {
    RUN.with_borrow_mut(|slot| {
        let r = slot.as_deref_mut().ok_or("closed session")?;
        if !ptr::eq(ptr::from_ref(r).cast::<c_void>(), s) {
            return Err("stale session".into());
        }
        f(r)
    })
}
fn result(value: Result<(), JsValue>, err: *mut Error) -> Status {
    match value {
        Ok(()) => OK,
        Err(e) => {
            if !err.is_null() {
                unsafe {
                    (*err).set(
                        "siglus.web",
                        &e.as_string().unwrap_or_else(|| format!("{e:?}")),
                    )
                }
            }
            CORE_ERROR
        }
    }
}
fn surface(size: Extent) -> SurfaceInfo {
    SurfaceInfo {
        kind: SURFACE_CPU,
        pixel_format: PIXEL_RGBA8,
        color: COLOR_SRGB,
        alpha: ALPHA_OPAQUE,
        rows: ROWS_TOP_DOWN,
        logical: size,
        raster: size,
        stride: u64::from(size.width) * 4,
    }
}
unsafe extern "C" fn initialize(d: *const Diagnostics, _: *mut Error) -> Status {
    if d.is_null() || !d.is_aligned() || !unsafe { (*d).header.accepts::<Diagnostics>() } {
        return INVALID_ARGUMENT;
    }
    OK
}
unsafe extern "C" fn describe(out: *mut Descriptor, _: *mut Error) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    const FORMAT: Bytes = Bytes::from_static(b"siglus.scene_pck");
    unsafe {
        out.write(Descriptor {
            header: Header::of::<Descriptor>(),
            family_id: Bytes::from_static(b"siglus"),
            plugin_id: Bytes::from_static(b"siglus_rs"),
            version: Bytes::from_static(b"1.1.0"),
            behavior: Some(
                shinki_emu_abi::behaviors!(CAP_CPU_SURFACE => 1, CAP_DIRECT_SURFACE => 1),
            ),
            formats: &FORMAT,
            format_count: 1,
            configuration: ptr::null(),
            configuration_count: 0,
            display_name: Bytes::from_static(b"siglus_rs"),
            family_name: Bytes::from_static(b"Siglus"),
            render: RenderExtentSupport::default(),
        })
    };
    OK
}
unsafe extern "C" fn probe(path: Bytes, out: *mut ProbeResult, _: *mut Error) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    if unsafe { path.text(32768) } != Ok("/game")
        || !MOUNT.with_borrow(|m| {
            m.as_ref().is_some_and(|m| {
                m.files.iter().any(|v| {
                    js_sys::Array::from(&v).get(0).as_string().is_some_and(|v| {
                        ["Scene.pck"]
                            .iter()
                            .any(|name| v.eq_ignore_ascii_case(name))
                    })
                })
            })
        })
    {
        return NO_MATCH;
    }
    unsafe {
        out.write(ProbeResult {
            game_id: Bytes::from_static(b"siglus"),
            format: Bytes::from_static(b"siglus.scene_pck"),
            confidence_permyriad: 9000,
            reserved: 0,
        })
    }
    OK
}
unsafe extern "C" fn open(
    req: *const OpenRequest,
    out: *mut OpenResult,
    err: *mut Error,
) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    // A failed open must never publish a stale session handle.
    unsafe { ptr::addr_of_mut!((*out).session).write(ptr::null_mut()) }
    if req.is_null() || !req.is_aligned() {
        return INVALID_ARGUMENT;
    }
    if RUN.with_borrow(Option::is_some) {
        return INVALID_STATE;
    }
    let req = unsafe { &*req };
    if !req.header.accepts::<OpenRequest>()
        || req.session_epoch == 0
        || req.host.cancellation.is_cancelled.is_none()
        || !req.host.header.accepts::<HostServices>()
        || unsafe { req.game_path.text(32768) } != Ok("/game")
    {
        return INVALID_ARGUMENT;
    }
    if req.configuration_count != 0 || req.render_extent != Extent::default() {
        return UNSUPPORTED;
    }
    let size = Extent {
        width: req.window.drawable_width,
        height: req.window.drawable_height,
    };
    if surface(size).validate().is_err() {
        return INVALID_ARGUMENT;
    }
    let Some(_) = MOUNT.take() else {
        return INVALID_STATE;
    };
    let engine = match WebEngine::new(size.width, size.height) {
        Ok(e) => e,
        Err(e) => return result(Err(e), err),
    };
    let mut run = Box::new(Running {
        pointer: (0., 0.),
        engine,
        size,
        id: FrameIdentity {
            session_epoch: req.session_epoch,
            output_epoch: 1,
            generation: 0,
        },
        status: SESSION_RUNNING,
        time: 0,
        cancellation: req.host.cancellation,
    });
    let session = ptr::from_mut(run.as_mut()).cast();
    RUN.set(Some(run));
    unsafe {
        out.write(OpenResult {
            session,
            context_epoch: 1,
            output_epoch: 1,
            surface: surface(size),
        })
    }
    OK
}
unsafe extern "C" fn advance(
    s: Session,
    ns: u64,
    displayed: *mut FrameIdentity,
    err: *mut Error,
) -> Status {
    if displayed.is_null() || !displayed.is_aligned() {
        return INVALID_ARGUMENT;
    }

    result(
        with_session(s, |r| {
            unsafe { displayed.write(r.id) }
            if r.status != SESSION_RUNNING {
                return Ok(());
            }
            if unsafe {
                r.cancellation.is_cancelled.unwrap()(r.cancellation.context, r.id.session_epoch)
            } != 0
            {
                r.status = SESSION_FINISHED;
                return Ok(());
            }
            r.engine.step(ns as f64 / 1e6)?;
            r.time = ns;
            r.id.generation += 1;
            unsafe { displayed.write(r.id) }
            Ok(())
        }),
        err,
    )
}
unsafe extern "C" fn input(
    s: Session,
    events: *const InputEvent,
    count: usize,
    err: *mut Error,
) -> Status {
    let Ok(events) = (unsafe { borrowed_array(events, count, 256) }) else {
        return INVALID_ARGUMENT;
    };
    result(
        with_session(s, |r| {
            for e in events {
                if matches!(
                    e.kind,
                    INPUT_POINTER_MOVE | INPUT_POINTER_BUTTON | INPUT_WHEEL
                ) && e.displayed != r.id
                {
                    return Err("stale frame".into());
                }
                let (kind, code, value) = match e.kind {
                    INPUT_WINDOW => {
                        let size = Extent {
                            width: e.window.drawable_width,
                            height: e.window.drawable_height,
                        };
                        if surface(size).validate().is_err() {
                            return Err("invalid size".into());
                        }
                        r.engine.resize(size.width, size.height)?;
                        r.size = size;
                        r.id.output_epoch += 1;
                        r.id.generation = 0;
                        continue;
                    }
                    INPUT_POINTER_MOVE => (1, 0, 0.),
                    INPUT_POINTER_BUTTON => {
                        (if e.pressed == 1 { 2 } else { 3 }, e.button as i32, 0.)
                    }
                    INPUT_KEY => (
                        if e.pressed == 1 { 4 } else { 5 },
                        unsafe { e.logical_key.text(16) }
                            .ok()
                            .and_then(|v| v.parse().ok())
                            .ok_or("invalid virtual key")?,
                        0.,
                    ),
                    INPUT_WHEEL => (6, 0, e.y as f32),
                    INPUT_POINTER_CANCEL => (7, 0, 0.),
                    _ => return Err("invalid event".into()),
                };
                if matches!(e.kind, INPUT_POINTER_MOVE | INPUT_POINTER_BUTTON) {
                    r.pointer = (e.x as f32, e.y as f32);
                }
                let (x, y) = if e.kind == INPUT_WHEEL {
                    r.pointer
                } else {
                    (e.x as f32, e.y as f32)
                };
                r.engine.input(kind, x, y, code, value)?
            }
            Ok(())
        }),
        err,
    )
}
unsafe extern "C" fn set_paused(s: Session, paused: u32, err: *mut Error) -> Status {
    if paused > 1 {
        return INVALID_ARGUMENT;
    }
    result(
        with_session(s, |r| {
            r.engine.pause(paused)?;
            r.status = if paused == 1 {
                SESSION_PAUSED
            } else {
                SESSION_RUNNING
            };
            Ok(())
        }),
        err,
    )
}
unsafe extern "C" fn control(s: Session, cmd: u32, err: *mut Error) -> Status {
    if cmd != CONTROL_CORE_BASE {
        return UNSUPPORTED;
    }
    result(with_session(s, |r| r.engine.request_close()), err)
}
unsafe extern "C" fn state(s: Session, out: *mut SessionState, err: *mut Error) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    result(
        with_session(s, |r| {
            unsafe {
                out.write(SessionState {
                    state: r.status,
                    flags: 0,
                    context_epoch: 1,
                    output_epoch: r.id.output_epoch,
                    error: Error::default(),
                })
            }
            Ok(())
        }),
        err,
    )
}
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch,js_name=shinkiReadSurface)]
    fn read_surface() -> Result<js_sys::Uint8Array, JsValue>;
}
unsafe extern "C" fn frame(
    s: Session,
    shown: FrameIdentity,
    out: *mut FrameSurface,
    err: *mut Error,
) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    result(
        with_session(s, |r| {
            let info = surface(r.size);
            let mut cpu = CpuLease::empty();
            let state = if r.id.generation == 0 {
                FRAME_PENDING
            } else if r.id == shown {
                FRAME_UNCHANGED
            } else {
                let pixels = std::sync::Arc::new(read_surface()?.to_vec());
                if info.cpu_bytes() != Ok(pixels.len()) {
                    return Err("invalid readback".into());
                }
                cpu = CpuLease::share(&pixels, Vec::as_slice);
                FRAME_READY
            };
            unsafe {
                out.write(FrameSurface {
                    state,
                    reserved: 0,
                    identity: r.id,
                    timestamp_ns: r.time,
                    info,
                    cpu,
                })
            }
            Ok(())
        }),
        err,
    )
}
unsafe extern "C" fn cancel(s: Session) {
    let _ = with_session(s, |r| {
        r.status = SESSION_FINISHED;
        Ok(())
    });
}
unsafe extern "C" fn close(s: Session, _err: *mut Error) -> Status {
    if s.is_null() {
        return INVALID_ARGUMENT;
    }
    if with_session(s, |_| Ok(())).is_err() {
        return INVALID_STATE;
    }
    RUN.take();
    OK
}
unsafe extern "C" fn extension(
    name: shinki_emu_abi::Bytes,
    version: u32,
    output: *mut *const std::ffi::c_void,
) -> shinki_emu_abi::Status {
    unsafe { shinki_emu_abi::extensions_v1(resolve_v1, name, version, output) }
}

unsafe extern "C" fn resolve_v1(name: Bytes, version: u32, out: *mut *const c_void) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    unsafe { *out = ptr::null() }
    if version != 1 {
        return UNSUPPORTED;
    }
    let table = match unsafe { name.as_slice(128) } {
        Ok(COOPERATIVE_PUMP_EXTENSION) => ptr::from_ref(&PUMP_API).cast(),
        Ok(SESSION_PAUSE_EXTENSION) => ptr::from_ref(&PAUSE_API).cast(),
        Ok(id) => match STANDARD.resolve(id, version) {
            Some(table) => table,
            None => return UNSUPPORTED,
        },
        Err(_) => return INVALID_ARGUMENT,
    };
    unsafe { *out = table }
    OK
}
static STANDARD: StandardExtensions =
    standard_extensions!(Some(initialize), Some(probe), Some(control), Some(frame));
static API: CoreApi = CoreApi {
    header: Header::of::<CoreApi>(),
    layout: CORE_LAYOUT,
    describe: Some(describe),
    open: Some(open),
    input: Some(input),
    state: Some(state),
    cancel: Some(cancel),
    close: Some(close),
    extension: Some(extension),
};
/// # Safety
/// The caller provides an aligned writable pointer in the instance's memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shinki_emu_query(version: u32, out: *mut *const CoreApi) -> Status {
    if out.is_null() || !out.is_aligned() {
        return INVALID_ARGUMENT;
    }
    unsafe { *out = ptr::null() }
    if version != ABI_VERSION {
        return UNSUPPORTED;
    }
    unsafe { *out = &API }
    OK
}
