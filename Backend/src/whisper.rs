// The C++ adapter is the boundary to ggml's CPU/Metal engine. All audio
// supplied here is platform-neutral mono 16 kHz PCM.
use std::ffi::{c_char, c_void, CStr, CString};

unsafe extern "C" {
    fn call_whisper_open(path: *const c_char, use_gpu: bool) -> *mut c_void;
    fn call_whisper_close(context: *mut c_void);
    fn call_whisper_decode(
        context: *mut c_void,
        audio: *const f32,
        count: i32,
        prompt: *const c_char,
    ) -> *mut c_char;
    fn call_whisper_free_text(text: *mut c_char);
}
const PROMPT: &CStr =
    c"Raduemia. The Raduemian Codex. Article, subsection, Warden, Magistrate, the Sundering.";

pub struct Whisper(*mut c_void);

impl Drop for Whisper {
    fn drop(&mut self) {
        unsafe { call_whisper_close(self.0) };
    }
}

/// # Safety
/// Path must be a valid NUL-terminated string for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_whisper_open(
    path: *const c_char,
    use_gpu: bool,
) -> *mut Whisper {
    if path.is_null() {
        return std::ptr::null_mut();
    }
    let context = unsafe { call_whisper_open(path, use_gpu) };
    if context.is_null() {
        std::ptr::null_mut()
    } else {
        Box::into_raw(Box::new(Whisper(context)))
    }
}

/// # Safety
/// Context must be live and exclusive, and audio must contain count readable samples.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_whisper_decode(
    context: *mut Whisper,
    audio: *const f32,
    count: usize,
) -> *mut c_char {
    let Some(context) = (unsafe { context.as_mut() }) else {
        return std::ptr::null_mut();
    };
    let Ok(count) = i32::try_from(count) else {
        return std::ptr::null_mut();
    };
    if audio.is_null() || count == 0 {
        return std::ptr::null_mut();
    }
    let text = unsafe { call_whisper_decode(context.0, audio, count, PROMPT.as_ptr()) };
    if text.is_null() {
        return std::ptr::null_mut();
    }
    let result = CString::new(unsafe { CStr::from_ptr(text) }.to_string_lossy().trim()).ok();
    unsafe { call_whisper_free_text(text) };
    result.map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// A non-null context must be live and owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_whisper_close(context: *mut Whisper) {
    if !context.is_null() {
        drop(unsafe { Box::from_raw(context) });
    }
}
