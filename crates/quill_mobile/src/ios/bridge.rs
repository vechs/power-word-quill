//! Narrow synchronous ABI used by the UIKit host in platform/ios.
use super::*;
use gpui::{App, TaskExt as _, WindowOptions};
use std::ffi::{CStr, c_char};

// SAFETY: Single exported symbol, called exactly once on the main thread before GPUI launches.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn pwq_ios_register() {
    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        cx.open_window(WindowOptions::default(), |_, cx| {
            cx.new(|cx| View::start(cx))
        })
        .detach_and_log_err(cx);
    }));
}

// SAFETY: UIKit passes two live NUL-terminated UTF-8 buffers for this call only.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn pwq_ios_connect(origin: *const c_char, token: *const c_char) {
    if origin.is_null() || token.is_null() {
        return;
    }
    // SAFETY: Both pointers satisfy the host contract above. No reference escapes.
    #[expect(unsafe_code)]
    let pair = unsafe {
        (
            CStr::from_ptr(origin).to_str(),
            CStr::from_ptr(token).to_str(),
        )
    };
    if let (Ok(address), Ok(key)) = pair {
        connect(address, key.to_owned());
    }
}

// SAFETY: Unique C symbol without arguments. It only invalidates our in-memory account.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn pwq_ios_close() {
    disconnect();
}

// SAFETY: Called by the main-thread display link to keep old frames hidden on account changes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "C" fn pwq_ios_current_frame() -> bool {
    STATE
        .lock()
        .is_ok_and(|s| s.generation == DRAWN.load(std::sync::atomic::Ordering::Acquire))
}
