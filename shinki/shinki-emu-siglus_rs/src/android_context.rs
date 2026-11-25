use super::{Failure, Result, abi, boundary};
use siglus_scene_vm::android_host;
use std::ffi::c_void;

const CODE: &str = "SHINKI_EMU_SIGLUS_ANDROID_CONTEXT";

pub(super) static API: abi::AndroidContextV1 = abi::AndroidContextV1 {
    header: abi::Header::of::<abi::AndroidContextV1>(),
    initialize: Some(initialize),
};

unsafe extern "C" fn initialize(
    java_vm: *mut c_void,
    application: *mut c_void,
    error: *mut abi::Error,
) -> abi::Status {
    boundary(error, || {
        if java_vm.is_null() || application.is_null() {
            return Err(Failure::new(
                abi::INVALID_ARGUMENT,
                CODE,
                "JavaVM and Application global reference are required",
            ));
        }
        if !unsafe { android_host::initialize_ndk_context(java_vm, application) } {
            return Err(Failure::new(
                abi::INVALID_STATE,
                CODE,
                "Android context is already bound to different process references",
            ));
        }
        Ok(())
    })
}

pub(super) fn require_initialized() -> Result<()> {
    if !android_host::ndk_context_initialized() {
        return Err(Failure::new(
            abi::INVALID_STATE,
            CODE,
            "activate the Android context before opening a session",
        ));
    }
    Ok(())
}
