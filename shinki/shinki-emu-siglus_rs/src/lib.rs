//! Shinki C boundary. Native VM, render, audio and save remain in siglus_scene_vm.
use shinki_emu_abi as abi;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicBool, Ordering},
};
#[cfg(all(feature = "dynamic", target_os = "android"))]
mod android_context;
mod configuration;
mod frames;
mod input;
mod platform;
mod session;

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
type Result<T, E = Failure> = std::result::Result<T, E>;
#[derive(Clone, Debug)]
struct Failure {
    status: abi::Status,
    code: &'static str,
    message: String,
}
impl Failure {
    fn new(status: abi::Status, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
    fn native(error: impl std::fmt::Display) -> Self {
        Self::new(
            abi::CORE_ERROR,
            "SHINKI_EMU_SIGLUS_ENGINE",
            format!("{error:#}"),
        )
    }
    fn error(&self) -> abi::Error {
        let mut e = abi::Error::default();
        e.set(self.code, &self.message);
        e
    }
}
impl From<abi::Status> for Failure {
    fn from(status: abi::Status) -> Self {
        Self::new(
            status,
            "SHINKI_EMU_SIGLUS_ARGUMENT",
            "invalid or unsupported ABI request",
        )
    }
}
fn boundary(error: *mut abi::Error, f: impl FnOnce() -> Result<()>) -> abi::Status {
    let result = catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(Failure::new(
            abi::PANICKED,
            "SHINKI_EMU_SIGLUS_PANIC",
            "native boundary panicked",
        ))
    });
    match result {
        Ok(()) => {
            if !error.is_null() {
                unsafe { *error = abi::Error::default() };
            }
            abi::OK
        }
        Err(failure) => {
            if !error.is_null() {
                unsafe { *error = failure.error() };
            }
            failure.status
        }
    }
}
fn initialized() -> Result<()> {
    if INITIALIZED.load(Ordering::Acquire) {
        Ok(())
    } else {
        Err(abi::INVALID_STATE.into())
    }
}
unsafe extern "C" fn initialize(
    diagnostics: *const abi::Diagnostics,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        let d = unsafe { diagnostics.as_ref() }.ok_or(abi::INVALID_ARGUMENT)?;
        if !d.header.accepts::<abi::Diagnostics>() || d.emit.is_none() || d.flush.is_none() {
            return Err(abi::INVALID_ARGUMENT.into());
        }
        #[cfg(feature = "dynamic")]
        unsafe { abi::diagnostic_bridge::install(*d) }.map_err(|status| {
            Failure::new(
                status,
                "SHINKI_EMU_FAMILY_DIAGNOSTIC_INIT",
                "diagnostic bridge initialization failed",
            )
        })?;
        INITIALIZED.store(true, Ordering::Release);
        Ok(())
    })
}
static API: abi::CoreApi = abi::CoreApi {
    header: abi::Header::of::<abi::CoreApi>(),
    layout: shinki_emu_abi::CORE_LAYOUT,
    describe: Some(configuration::describe),
    open: Some(session::open),
    input: Some(session::input),
    state: Some(session::state),
    cancel: Some(session::cancel),
    close: Some(session::close),
    extension: Some(extension),
};
unsafe extern "C" fn extension(
    name: abi::Bytes,
    version: u32,
    output: *mut *const std::ffi::c_void,
) -> abi::Status {
    unsafe { abi::extensions_v1(resolve_v1, name, version, output) }
}

unsafe extern "C" fn resolve_v1(
    id: abi::Bytes,
    version: u32,
    out: *mut *const std::ffi::c_void,
) -> abi::Status {
    if out.is_null() || !out.is_aligned() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { *out = std::ptr::null() };
    const STANDARD: shinki_emu_abi::StandardExtensions = shinki_emu_abi::standard_extensions!(
        Some(initialize),
        Some(configuration::probe),
        Some(session::control),
        Some(session::frame),
    );
    if let Some(table) = STANDARD.resolve(unsafe { id.as_slice(128) }.unwrap_or_default(), version) {
        unsafe { out.write(table) };
        return shinki_emu_abi::OK;
    }
    #[cfg(all(feature = "dynamic", target_os = "android"))]
    if version == abi::ANDROID_CONTEXT_VERSION
        && unsafe { id.as_slice(abi::ANDROID_CONTEXT_EXTENSION.len()) }
            == Ok(abi::ANDROID_CONTEXT_EXTENSION)
    {
        unsafe { *out = (&raw const android_context::API).cast() };
        return abi::OK;
    }
    abi::UNSUPPORTED
}
/// Static registration and dynamic export use this exact table.
///
/// # Safety
/// A non-null `out` must point to writable storage for one core-table pointer.
pub unsafe extern "C" fn query(version: u32, out: *mut *const abi::CoreApi) -> abi::Status {
    if out.is_null() {
        return abi::INVALID_ARGUMENT;
    }
    unsafe { *out = std::ptr::null() };
    if version != abi::ABI_VERSION {
        return abi::UNSUPPORTED;
    }
    unsafe { *out = &API };
    abi::OK
}

/// Dynamic export of [`query`]; both return the same native core table.
///
/// # Safety
/// A non-null `out` must point to writable storage for one core-table pointer.
#[cfg(feature = "dynamic")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shinki_emu_query(
    version: u32,
    out: *mut *const abi::CoreApi,
) -> abi::Status {
    unsafe { query(version, out) }
}

#[cfg(test)]
#[path = "boundary_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../crates/siglus_scene_vm/tests/support/scene_fixture.rs"]
mod scene_fixture;

#[test]
fn negotiate_native_v4() {
    use shinki_emu_abi as v4;
    let mut raw = &raw const API;
    unsafe {
        assert_eq!(query(3, &mut raw), v4::UNSUPPORTED);
        assert!(raw.is_null());
        assert_eq!(query(4, &mut raw), v4::OK);
        let api = raw.as_ref().unwrap();
        api.validate().unwrap();
        assert!(
            api.table::<v4::DiagnosticsSinkV1>(
                v4::DIAGNOSTICS_EXTENSION,
                v4::DiagnosticsSinkV1::HEADER
            )
            .unwrap()
            .unwrap()
            .initialize
            .is_some()
        );
        assert!(
            api.table::<v4::ProbeV1>(v4::PROBE_EXTENSION, v4::ProbeV1::HEADER)
                .unwrap()
                .unwrap()
                .probe
                .is_some()
        );
        assert!(
            api.table::<v4::SessionControlV1>(
                v4::SESSION_CONTROL_EXTENSION,
                v4::SessionControlV1::HEADER
            )
            .unwrap()
            .unwrap()
            .control
            .is_some()
        );
        assert!(
            api.table::<v4::CpuFrameV1>(v4::CPU_FRAME_EXTENSION, v4::CpuFrameV1::HEADER)
                .unwrap()
                .unwrap()
                .frame
                .is_some()
        );
        let mut table = raw.cast();
        assert_eq!(
            api.extension.unwrap()(v4::Bytes::new(v4::CPU_FRAME_EXTENSION), 2, &mut table),
            v4::INCOMPATIBLE
        );
        assert!(table.is_null());
    }
}
