use super::*;

#[test]
fn unsupported_extensions_leave_registration_and_errors_untouched() {
    let initialized = INITIALIZED.load(Ordering::Acquire);
    let active = ACTIVE.load(Ordering::Acquire);
    let mut api = std::ptr::null();
    assert_eq!(unsafe { query(abi::ABI_VERSION, &mut api) }, abi::OK);
    assert!(std::ptr::eq(api, &API));
    for (name, version) in [
        (abi::MODULE_OWNER_EXTENSION, abi::MODULE_OWNER_VERSION),
        (b"shinki.emu.multi_core".as_slice(), 1),
        (b"unknown.extension".as_slice(), 1),
        (abi::MODULE_OWNER_EXTENSION, u32::MAX),
    ] {
        let mut extension = api.cast();
        assert_eq!(
            unsafe { API.extension.unwrap()(abi::Bytes::new(name), version, &mut extension) },
            abi::UNSUPPORTED,
        );
        assert!(extension.is_null());
    }
    assert_eq!(
        unsafe { API.extension.unwrap()(abi::Bytes::EMPTY, 1, std::ptr::null_mut()) },
        abi::INVALID_ARGUMENT,
    );
    assert_eq!(unsafe { query(0, &mut api) }, abi::UNSUPPORTED);
    assert!(api.is_null());
    assert_eq!(unsafe { query(abi::ABI_VERSION, &mut api) }, abi::OK);
    assert!(std::ptr::eq(api, &API));
    assert_eq!(INITIALIZED.load(Ordering::Acquire), initialized);
    assert_eq!(ACTIVE.load(Ordering::Acquire), active);

    let mut error = abi::Error::default();
    error.set("previous.error", "previous operation failed");
    assert_eq!(boundary(&mut error, || Ok(())), abi::OK);
    assert_eq!(error.code_len, 0);
    assert_eq!(error.message_len, 0);
    assert_standalone_runtime_matches_the_native_abi();
}

fn assert_standalone_runtime_matches_the_native_abi() {
    let runtime: serde_json::Value =
        serde_json::from_str(include_str!("../../../.shinki/runtime.json")).unwrap();
    assert_eq!(runtime["android_context"], "required");
    let mut api = std::ptr::null();
    assert_eq!(unsafe { query(abi::ABI_VERSION, &mut api) }, abi::OK);
    assert!(!api.is_null());
    let api = unsafe { &*api };

    let mut extension = std::ptr::null();
    let status = unsafe {
        api.extension.unwrap()(
            abi::Bytes::new(b"shinki.emu.android_context"),
            1,
            &mut extension,
        )
    };
    if cfg!(all(target_os = "android", feature = "dynamic")) {
        assert_eq!(status, abi::OK);
        assert!(!extension.is_null());
    } else {
        assert_eq!(status, abi::UNSUPPORTED);
        assert!(extension.is_null());
    }

    unsafe extern "C" fn emit(_: *mut std::ffi::c_void, _: *const abi::LogRecord) {}
    unsafe extern "C" fn flush(_: *mut std::ffi::c_void) {}
    let diagnostics = abi::Diagnostics {
        header: abi::Header::of::<abi::Diagnostics>(),
        context: std::ptr::null_mut(),
        emit: Some(emit),
        flush: Some(flush),
    };
    assert_eq!(
        unsafe { api.table::<abi::DiagnosticsSinkV1>(abi::DIAGNOSTICS_EXTENSION, abi::DiagnosticsSinkV1::HEADER).unwrap().unwrap().initialize.unwrap()(&diagnostics, std::ptr::null_mut()) },
        abi::OK,
    );
    let mut descriptor = std::mem::MaybeUninit::uninit();
    assert_eq!(
        unsafe { api.describe.unwrap()(descriptor.as_mut_ptr(), std::ptr::null_mut()) },
        abi::OK,
    );
    let descriptor = unsafe { descriptor.assume_init() };
    let text = |value: abi::Bytes| unsafe { value.text(256).unwrap() };
    assert_eq!(runtime["display_name"], text(descriptor.display_name));
    assert_eq!(
        runtime["implementations"],
        serde_json::json!([{
            "plugin_id": text(descriptor.plugin_id),
            "family_id": text(descriptor.family_id),
        }]),
    );
}

#[test]
fn unsupported_boundary_error_does_not_poison_the_next_call() {
    let mut error = abi::Error::default();
    assert_eq!(
        boundary(&mut error, || Err(abi::UNSUPPORTED.into())),
        abi::UNSUPPORTED,
    );
    assert_ne!(error.code_len, 0);
    assert_eq!(boundary(&mut error, || Ok(())), abi::OK);
    assert_eq!(error.code_len, 0);
    assert_eq!(error.message_len, 0);
    assert_eq!(boundary(std::ptr::null_mut(), || Ok(())), abi::OK);
}

#[test]
fn native_error_preserves_its_cause_chain() {
    let error = unsafe { siglus_scene_vm::host::cstr_required(std::ptr::null(), "device") }
        .expect_err("null native input must fail")
        .context("request_device");
    let failure = Failure::native(error);
    assert_eq!(failure.status, abi::CORE_ERROR);
    assert_eq!(failure.code, "SHINKI_EMU_SIGLUS_ENGINE");
    assert_eq!(failure.message, "request_device: device is null");
}

