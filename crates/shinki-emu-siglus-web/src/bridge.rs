// SPDX-License-Identifier: MPL-2.0
// Adapted from Project-Shinkirou/ethornell-rs 18c7f901e9f05a5719c04bfe1a48f3470d662d24.
//! Instance-local host thunk. CoreKit pointers never cross WASM memories.
use super::*;

use std::mem::MaybeUninit;

fn check(status: Status) -> Result<(), JsValue> {
    if status == OK {
        Ok(())
    } else {
        Err(format!("CoreKit v4 status {status}").into())
    }
}
fn checked(status: Status, e: Error) -> Result<(), JsValue> {
    if status != OK && e.message_len != 0 {
        return Err(
            String::from_utf8_lossy(&e.message[..e.message_len as usize])
                .into_owned()
                .into(),
        );
    }
    check(status)
}
unsafe extern "C" fn cancelled(_: *mut c_void, _: u64) -> u32 {
    0
}
unsafe extern "C" fn emit(_: *mut c_void, _: *const LogRecord) {}
unsafe extern "C" fn flush(_: *mut c_void) {}
fn window(width: u32, height: u32) -> WindowState {
    WindowState {
        drawable_width: width,
        drawable_height: height,
        scale_factor: 1.,
        focused: 1,
        suspended: 0,
    }
}

fn initialize_api(query: js_sys::Function) -> Result<CoreApi, JsValue> {
    // The Worker resolves the export from the downloaded module. Never
    // dereference an untrusted offset returned by a JavaScript callback.
    let mut raw: *const CoreApi = ptr::null();
    let slot = ptr::from_mut(&mut raw) as usize;
    let status = query.call2(
        &JsValue::UNDEFINED,
        &ABI_VERSION.into(),
        &(slot as u32).into(),
    )?;
    if status.as_f64() != Some(OK as f64) || !ptr::eq(raw, &API) {
        return Err("CoreKit ABI query failed".into());
    }

    // SAFETY: the table and descriptors are static in this instance. All
    // borrowed buffers live until the corresponding synchronous call returns.
    unsafe {
        if raw.is_null() || !raw.is_aligned() || !(*raw).header.accepts::<CoreApi>() {
            return Err("invalid CoreKit table".into());
        }
        let api = *raw;
        api.validate().map_err(|_| "invalid CoreApi")?;
        let mut err = Error::default();
        let diagnostics = Diagnostics {
            header: Header::of::<Diagnostics>(),
            context: ptr::null_mut(),
            emit: Some(emit),
            flush: Some(flush),
        };
        check(api
            .table::<DiagnosticsSinkV1>(DIAGNOSTICS_EXTENSION, DiagnosticsSinkV1::HEADER)
            .map_err(|_| "invalid diagnostics")?
            .and_then(|t| t.initialize)
            .ok_or("missing diagnostics")?(
            &diagnostics, &mut err
        ))?;
        let mut desc = MaybeUninit::uninit();
        check(api.describe.unwrap()(desc.as_mut_ptr(), &mut err))?;
        let desc = desc.assume_init();
        desc.validate().map_err(|_| "invalid descriptor")?;
        if desc.plugin_id.text(128) != Ok("siglus_rs") || desc.family_id.text(128) != Ok("siglus") {
            return Err("wrong producer".into());
        }
        Ok(api)
    }
}

thread_local! {
    static LAST_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[wasm_bindgen]
pub struct CoreKitSession {
    api: CoreApi,
    pump: CooperativePumpV1,
    frame_api: CpuFrameV1,
    control_api: SessionControlV1,
    pause_api: SessionPauseV1,
    session: Session,
    shown: FrameIdentity,
    size: WindowState,
}
#[wasm_bindgen]
impl CoreKitSession {
    #[wasm_bindgen(constructor)]
    pub fn new(
        query: js_sys::Function,
        files: js_sys::Array,
        width: u32,
        height: u32,
    ) -> Result<Self, JsValue> {
        if RUN.with_borrow(Option::is_some) {
            return Err("session already active".into());
        }
        let api = initialize_api(query)?;
        let mut err = Error::default();
        unsafe {
            let pump = api
                .cooperative_pump()
                .map_err(|_| "invalid pump")?
                .ok_or("missing pump")?;
            let mut ext = ptr::null();
            check(api.extension.unwrap()(
                Bytes::new(SESSION_PAUSE_EXTENSION),
                SESSION_PAUSE_VERSION,
                &mut ext,
            ))?;
            let pause = ext.cast::<SessionPauseV1>();
            if pause.is_null()
                || !pause.is_aligned()
                || (*pause).header.version != SESSION_PAUSE_VERSION
                || (*pause).header.size < SessionPauseV1::HEADER.size
                || (*pause).set_paused.is_none()
            {
                return Err("invalid pause table".into());
            }
            let frame_api = api
                .table::<CpuFrameV1>(CPU_FRAME_EXTENSION, CpuFrameV1::HEADER)
                .map_err(|_| "invalid frame table")?
                .filter(|t| t.frame.is_some())
                .ok_or("missing frame")?;
            let control_api = api
                .table::<SessionControlV1>(SESSION_CONTROL_EXTENSION, SessionControlV1::HEADER)
                .map_err(|_| "invalid control table")?
                .filter(|t| t.control.is_some())
                .ok_or("missing control")?;
            let probe_fn = api
                .table::<ProbeV1>(PROBE_EXTENSION, ProbeV1::HEADER)
                .map_err(|_| "invalid probe table")?
                .and_then(|t| t.probe)
                .ok_or("missing probe")?;
            MOUNT.set(Some(Mount { files }));
            let path = Bytes::new(b"/game");
            let mut probe = MaybeUninit::uninit();
            let status = probe_fn(path, probe.as_mut_ptr(), &mut err);
            if status != OK {
                MOUNT.take();
                return Err(format!("CoreKit probe status {status}").into());
            }
            let mut host: HostServices = std::mem::zeroed();
            host.header = Header::of::<HostServices>();
            host.cancellation.is_cancelled = Some(cancelled);
            let size = window(width, height);
            let session_epoch = LAST_EPOCH.get().wrapping_add(1).max(1);
            LAST_EPOCH.set(session_epoch);
            let req = OpenRequest {
                services: ptr::null(),
                service_count: 0,
                header: Header::of::<OpenRequest>(),
                game_path: path,
                session_epoch,
                configuration: ptr::null(),
                configuration_count: 0,
                window: size,
                host,
                module_owner: ptr::null_mut(),
                render_extent: Extent::default(),
            };
            let mut opened = MaybeUninit::uninit();
            let status = api.open.unwrap()(&req, opened.as_mut_ptr(), &mut err);
            MOUNT.take();
            checked(status, err)?;
            let opened = opened.assume_init();
            if opened.surface.validate().is_err() {
                api.cancel.unwrap()(opened.session);
                api.close.unwrap()(opened.session, &mut err);
                return Err("invalid surface".into());
            }
            Ok(Self {
                api,
                pump,
                frame_api,
                control_api,
                pause_api: *pause,
                session: opened.session,
                shown: FrameIdentity {
                    session_epoch,
                    output_epoch: opened.output_epoch,
                    generation: 0,
                },
                size,
            })
        }
    }
    pub fn step(&mut self, now: f64) -> Result<(), JsValue> {
        let mut err = Error::default();
        let mut out = MaybeUninit::uninit();
        unsafe {
            let mut shown = self.shown;
            checked(
                (self.pump.advance.unwrap())(
                    self.session,
                    (now * 1e6) as u64,
                    &mut shown,
                    &mut err,
                ),
                err,
            )?;
            let mut err = Error::default();
            checked(
                self.api.state.unwrap()(self.session, out.as_mut_ptr(), &mut err),
                err,
            )?;
            let state = out.assume_init();
            state.validate().map_err(|_| "invalid session state")?;
            if shown.session_epoch != self.shown.session_epoch
                || state.output_epoch != shown.output_epoch
                || shown.output_epoch < self.shown.output_epoch
                || (shown.output_epoch == self.shown.output_epoch
                    && shown.generation < self.shown.generation)
            {
                return Err("stale pump output".into());
            }
            self.shown = shown;
        }
        Ok(())
    }
    // A canvas is presented directly. CPU consumers can request a real lease
    // without forcing a GPU readback for every frame.
    pub fn snapshot(&self) -> Result<Vec<u8>, JsValue> {
        let mut raw = MaybeUninit::uninit();
        let mut err = Error::default();
        unsafe {
            checked(
                self.frame_api.frame.unwrap()(
                    self.session,
                    FrameIdentity::default(),
                    raw.as_mut_ptr(),
                    &mut err,
                ),
                err,
            )?;
            let frame = CpuFrame::adopt(raw.assume_init(), self.shown.session_epoch)
                .map_err(|_| "invalid frame")?;
            if frame.identity() != self.shown {
                return Err("stale frame".into());
            }
            Ok(frame.pixels().to_vec())
        }
    }
    pub fn input(&self, kind: u32, x: f32, y: f32, code: i32, value: f32) -> Result<(), JsValue> {
        let key = code.to_string();
        let kind_id = match kind {
            1 => INPUT_POINTER_MOVE,
            2 | 3 => INPUT_POINTER_BUTTON,
            4 | 5 => INPUT_KEY,
            6 => INPUT_WHEEL,
            7 => INPUT_POINTER_CANCEL,
            8 => INPUT_WINDOW,
            _ => return Err("invalid input".into()),
        };
        let e = InputEvent {
            kind: kind_id,
            pressed: u32::from(matches!(kind, 2 | 4)),
            repeat: 0,
            button: if kind_id == INPUT_POINTER_BUTTON {
                code as u32
            } else {
                0
            },
            physical_key: Bytes::EMPTY,
            logical_key: if kind_id == INPUT_KEY {
                Bytes::new(key.as_bytes())
            } else {
                Bytes::EMPTY
            },
            x: x as f64,
            y: if kind == 6 { value } else { y } as f64,
            displayed: self.shown,
            window: self.size,
        };
        let mut err = Error::default();
        checked(
            unsafe { self.api.input.unwrap()(self.session, &e, 1, &mut err) },
            err,
        )
    }
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), JsValue> {
        self.size = window(w, h);
        self.input(8, 0., 0., 0, 0.)?;
        self.shown.output_epoch += 1;
        self.shown.generation = 0;
        Ok(())
    }
    pub fn pause(&self, mask: u32) -> Result<(), JsValue> {
        let mut err = Error::default();
        checked(
            unsafe {
                self.pause_api.set_paused.unwrap()(self.session, u32::from(mask != 0), &mut err)
            },
            err,
        )
    }
    #[wasm_bindgen(js_name=requestClose)]
    pub fn request_close(&self) -> Result<(), JsValue> {
        self.command(CONTROL_CORE_BASE)
    }
    #[wasm_bindgen(js_name=pollEvent)]
    pub fn poll_event(&self) -> Option<WebEvent> {
        RUN.with_borrow_mut(|r| {
            r.as_mut()?
                .engine
                .take_closed()
                .then_some(WebEvent { kind: 3 })
        })
    }
}

#[wasm_bindgen]
pub struct WebEvent {
    pub kind: u32,
}

impl CoreKitSession {
    fn command(&self, cmd: u32) -> Result<(), JsValue> {
        let mut err = Error::default();
        checked(
            unsafe { self.control_api.control.unwrap()(self.session, cmd, &mut err) },
            err,
        )
    }
}
impl Drop for CoreKitSession {
    fn drop(&mut self) {
        unsafe {
            self.api.cancel.unwrap()(self.session);
            self.api.close.unwrap()(self.session, &mut Error::default());
        }
    }
}
