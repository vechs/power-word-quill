// The C++ adapter is the boundary to ggml. All audio
// supplied here is platform-neutral mono 16 kHz PCM.
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::NonNull;

#[repr(C)]
struct NativeGpu {
    backend: *const c_char,
    description: *const c_char,
    integrated: bool,
}

unsafe extern "C" {
    fn call_whisper_gpu_info(index: i32, gpu: *mut NativeGpu) -> bool;
    fn call_whisper_open(path: *const c_char, gpu_index: i32) -> *mut c_void;
    fn call_whisper_close(context: *mut c_void);
    fn call_whisper_decode(
        context: *mut c_void,
        audio: *const f32,
        count: i32,
        prompt: *const c_char,
    ) -> *mut c_char;
    fn call_whisper_rewhisper_pass(
        context: *mut c_void,
        audio: *const f32,
        count: i32,
        before: *const c_char,
        after: *const c_char,
        beam_size: i32,
        confidence: *mut f32,
    ) -> *mut c_char;
    fn call_whisper_free_text(text: *mut c_char);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Acceleration {
    Auto,
    Cpu,
    Metal,
    Cuda,
    Rocm,
    Vulkan,
}

impl Acceleration {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Cpu => "CPU",
            Self::Metal => "Metal",
            Self::Cuda => "CUDA",
            Self::Rocm => "ROCm",
            Self::Vulkan => "Vulkan",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gpu {
    pub backend: Acceleration,
    pub name: String,
    integrated: bool,
    index: i32,
}

/// Lists GPUs recognized by the installed ggml build and driver. Model loading
/// probes the selected GPU again before using it for inference.
pub fn available_gpus() -> Vec<Gpu> {
    (0..i32::MAX)
        .map_while(|index| {
            let mut info = std::mem::MaybeUninit::<NativeGpu>::uninit();
            if !unsafe { call_whisper_gpu_info(index, info.as_mut_ptr()) } {
                return None;
            }
            Some((index, unsafe { info.assume_init() }))
        })
        .filter_map(|(index, info)| {
            let backend = match unsafe { CStr::from_ptr(info.backend) }.to_bytes() {
                b"MTL" | b"Metal" => Acceleration::Metal,
                b"CUDA" => Acceleration::Cuda,
                b"ROCm" => Acceleration::Rocm,
                b"Vulkan" => Acceleration::Vulkan,
                _ => return None,
            };
            let name = (!info.description.is_null())
                .then(|| unsafe { CStr::from_ptr(info.description) }.to_string_lossy())
                .filter(|name| !name.trim().is_empty())
                .map_or_else(|| format!("GPU {}", index + 1), |name| name.into_owned());
            Some(Gpu {
                backend,
                name,
                integrated: info.integrated,
                index,
            })
        })
        .collect()
}

fn candidates(mut devices: Vec<Gpu>, preferred: Acceleration) -> Vec<Gpu> {
    if preferred != Acceleration::Auto {
        devices.retain(|gpu| gpu.backend == preferred);
    }
    devices.sort_by_key(|gpu| (gpu.integrated, gpu.backend == Acceleration::Vulkan));
    devices
}

pub struct Whisper {
    context: NonNull<c_void>,
    acceleration: Acceleration,
}

impl Whisper {
    /// Legacy automatic GPU or CPU selection used by the macOS interface.
    pub fn open(path: &CStr, use_gpu: bool) -> Option<Self> {
        Self::open_with(
            path,
            if use_gpu {
                Acceleration::Auto
            } else {
                Acceleration::Cpu
            },
        )
    }

    /// Automatic selection tries suitable GPUs before CPU. An explicit GPU
    /// selection only tries devices provided by that backend.
    pub fn open_with(path: &CStr, preferred: Acceleration) -> Option<Self> {
        if preferred != Acceleration::Cpu {
            for gpu in candidates(available_gpus(), preferred) {
                if let Some(context) =
                    NonNull::new(unsafe { call_whisper_open(path.as_ptr(), gpu.index) })
                {
                    return Some(Self {
                        context,
                        acceleration: gpu.backend,
                    });
                }
            }
            if preferred != Acceleration::Auto {
                return None;
            }
        }
        NonNull::new(unsafe { call_whisper_open(path.as_ptr(), -1) }).map(|context| Self {
            context,
            acceleration: Acceleration::Cpu,
        })
    }

    pub fn acceleration(&self) -> Acceleration {
        self.acceleration
    }

    /// Transcribe mono 16 kHz PCM. A single caller owns the model at a time.
    pub fn decode(&mut self, audio: &[f32]) -> Option<CString> {
        let count = i32::try_from(audio.len()).ok()?;
        if count == 0 {
            return None;
        }
        let text = unsafe {
            call_whisper_decode(
                self.context.as_ptr(),
                audio.as_ptr(),
                count,
                std::ptr::null(),
            )
        };
        if text.is_null() {
            return None;
        }
        let result = CString::new(unsafe { CStr::from_ptr(text) }.to_string_lossy().trim()).ok();
        unsafe { call_whisper_free_text(text) };
        result
    }

    pub(crate) fn rewhisper_pass(&mut self, audio: &[f32], before: &CStr, after: &CStr, width: i32)
        -> Option<crate::rewhisper::Pass>
    {
        let count = i32::try_from(audio.len()).ok()?;
        let mut confidence = f32::NEG_INFINITY;
        let text = NonNull::new(unsafe {
            call_whisper_rewhisper_pass(self.context.as_ptr(), audio.as_ptr(), count,
                before.as_ptr(), after.as_ptr(), width, &mut confidence)
        })?;
        let result = unsafe { CStr::from_ptr(text.as_ptr()) }.to_string_lossy().trim().to_owned();
        unsafe { call_whisper_free_text(text.as_ptr()) };
        Some(crate::rewhisper::Pass { text: result, confidence })
    }
}

impl Drop for Whisper {
    fn drop(&mut self) {
        unsafe { call_whisper_close(self.context.as_ptr()) };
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
    Whisper::open(unsafe { CStr::from_ptr(path) }, use_gpu)
        .map_or(std::ptr::null_mut(), |context| {
            Box::into_raw(Box::new(context))
        })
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
    if audio.is_null() || count == 0 || count > i32::MAX as usize {
        return std::ptr::null_mut();
    }
    context
        .decode(unsafe { std::slice::from_raw_parts(audio, count) })
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// A non-null context must be live and owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_whisper_close(context: *mut Whisper) {
    if !context.is_null() {
        drop(unsafe { Box::from_raw(context) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_prefers_discrete_gpus_and_vendor_backends() {
        let devices = vec![
            Gpu {
                backend: Acceleration::Vulkan,
                name: "Intel".into(),
                integrated: true,
                index: 0,
            },
            Gpu {
                backend: Acceleration::Vulkan,
                name: "GeForce".into(),
                integrated: false,
                index: 1,
            },
            Gpu {
                backend: Acceleration::Cuda,
                name: "GeForce".into(),
                integrated: false,
                index: 2,
            },
        ];
        let ordered: Vec<_> = candidates(devices.clone(), Acceleration::Auto)
            .iter()
            .map(|gpu| gpu.index)
            .collect();
        assert_eq!(ordered, [2, 1, 0]);
        assert_eq!(candidates(devices.clone(), Acceleration::Cuda)[0].index, 2);
        assert!(candidates(devices, Acceleration::Rocm).is_empty());
    }
}
