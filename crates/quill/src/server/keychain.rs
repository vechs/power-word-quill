//! One best-effort, non-interactive macOS read for a saved server account.
use std::ffi::{CString, c_char};

#[allow(unsafe_code)]
unsafe extern "C" {
    fn pwq_silent_server_token(name: *const c_char, output: *mut u8, capacity: usize) -> bool;
}

pub(crate) fn silent_read(key: &str) -> Option<Vec<u8>> {
    let name = CString::new(key).ok()?;
    let mut bytes = vec![0; 64];
    // SAFETY: The NUL-terminated name and exactly 64 writable bytes stay
    // alive for this synchronous read. Swift retains neither pointer.
    #[expect(unsafe_code)]
    let success =
        unsafe { pwq_silent_server_token(name.as_ptr(), bytes.as_mut_ptr(), bytes.len()) };
    success.then_some(bytes)
}
