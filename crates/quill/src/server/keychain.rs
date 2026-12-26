//! One best-effort, non-interactive macOS read for a saved server account.
use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;

// GPUI stores Internet Passwords in the file-based login Keychain. That
// implementation predates LAContext and has its own process-wide UI switch.
// Keep these legacy calls confined to the one passive read during launch.
#[link(name = "Security", kind = "framework")]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn SecKeychainGetUserInteractionAllowed(allowed: *mut u8) -> i32;
    fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
}

#[allow(unsafe_code)]
unsafe extern "C" {
    fn pwq_silent_server_token(name: *const c_char, output: *mut u8, capacity: usize) -> bool;
}

pub(crate) fn silent_read(key: &str) -> Option<Vec<u8>> {
    static STARTUP: Mutex<()> = Mutex::new(());
    let name = CString::new(key).ok()?;
    let _exclusive = STARTUP.lock().ok()?;
    without_prompts(interaction, set_interaction, || read_token(&name))
}

fn interaction() -> Option<bool> {
    let mut allowed = 0_u8;
    // SAFETY: Security writes one Darwin Boolean to the stack and retains no pointer.
    #[expect(unsafe_code)]
    let status = unsafe { SecKeychainGetUserInteractionAllowed(&mut allowed) };
    (status == 0).then_some(allowed != 0)
}

fn set_interaction(allowed: bool) -> bool {
    // SAFETY: Security takes one Boolean by value. This affects only this process.
    #[expect(unsafe_code)]
    let status = unsafe { SecKeychainSetUserInteractionAllowed(u8::from(allowed)) };
    status == 0
}

fn without_prompts<T>(
    get: impl Fn() -> Option<bool>,
    set: impl Fn(bool) -> bool,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    if !get()? {
        return read();
    }
    if !set(false) {
        return None;
    }
    struct Restore<F: Fn(bool) -> bool>(F);
    impl<F: Fn(bool) -> bool> Drop for Restore<F> {
        fn drop(&mut self) {
            // A failure to restore leaves prompts disabled until relaunch.
            (self.0)(true);
        }
    }
    let _restore = Restore(set);
    // No await, event dispatch or network operations within this scope.
    // Restore even if confirmation fails or a locked item returns no result.
    if get()? {
        return None;
    }
    read()
}

fn read_token(name: &CStr) -> Option<Vec<u8>> {
    let mut bytes = vec![0; 64];
    // SAFETY: The NUL-terminated name and exactly 64 writable bytes stay
    // alive for this synchronous read. Swift retains neither pointer.
    #[expect(unsafe_code)]
    let success =
        unsafe { pwq_silent_server_token(name.as_ptr(), bytes.as_mut_ptr(), bytes.len()) };
    success.then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::without_prompts;
    use std::cell::Cell;

    #[test]
    fn only_restores_interaction_if_previously_allowed() {
        for initial in [true, false] {
            for result in [Some(17), None] {
                let allowed = Cell::new(initial);
                let writes = Cell::new(0);
                let value = without_prompts(
                    || Some(allowed.get()),
                    |state| {
                        writes.set(writes.get() + 1);
                        allowed.set(state);
                        true
                    },
                    || {
                        assert!(!allowed.get());
                        result
                    },
                );
                assert_eq!(value, result);
                assert_eq!(allowed.get(), initial);
                assert_eq!(writes.get(), if initial { 2 } else { 0 });
            }
        }
    }

    #[test]
    fn skips_legacy_lookup_if_silence_cannot_be_verified() {
        for (state, writable) in [(None, true), (Some(true), false), (Some(true), true)] {
            let restored = Cell::new(false);
            let value: Option<()> = without_prompts(
                || state,
                |allowed| {
                    restored.set(allowed);
                    writable
                },
                || panic!("must not request a credential"),
            );
            assert_eq!(value, None);
            assert_eq!(restored.get(), writable && state == Some(true));
        }
    }
}
