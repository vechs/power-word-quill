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
    fn call_whisper_run(
        context: *mut c_void,
        audio: *const f32,
        count: i32,
        prompt: *const i32,
        prompt_count: i32,
        beam_size: i32,
        max_tokens: i32,
    ) -> bool;
    fn call_whisper_token_logp(context: *mut c_void, segment: i32, index: i32, id: *mut i32)
        -> f32;

    // Stable C functions exported with the bundled whisper.cpp library. The
    // adapter above handles parameters and return types involving native structs.
    fn whisper_free(context: *mut c_void);
    fn whisper_n_text_ctx(context: *mut c_void) -> i32;
    fn whisper_token_eot(context: *mut c_void) -> i32;
    fn whisper_tokenize(
        context: *mut c_void,
        text: *const c_char,
        tokens: *mut i32,
        capacity: i32,
    ) -> i32;
    fn whisper_full_n_segments(context: *mut c_void) -> i32;
    fn whisper_full_get_segment_text(context: *mut c_void, segment: i32) -> *const c_char;
    fn whisper_full_n_tokens(context: *mut c_void, segment: i32) -> i32;
}

/// Execution backend preference for local inference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Acceleration {
    /// Select an available accelerator with CPU fallback.
    Auto,
    /// Run inference on the CPU.
    Cpu,
    /// Use Apple Metal.
    Metal,
    /// Use NVIDIA CUDA.
    Cuda,
    /// Use AMD ROCm.
    Rocm,
    /// Use the Vulkan compute backend.
    Vulkan,
}

impl Acceleration {
    /// Human-readable name of the backend.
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

/// An accelerator detected by the native adapter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gpu {
    /// Compute interface for this device.
    pub backend: Acceleration,
    /// Device name reported by the driver.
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

/// Loaded Whisper model and its local inference state.
pub struct Whisper {
    context: NonNull<c_void>,
    acceleration: Acceleration,
    vault: crate::vault::Vocabulary,
    next_hint: Option<(std::time::Instant, CString)>,
}

debug_summary!(Whisper, "acceleration" => acceleration);

impl Whisper {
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
                        vault: Default::default(),
                        next_hint: None,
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
            vault: Default::default(),
            next_hint: None,
        })
    }

    /// Report the backend in use.
    pub fn acceleration(&self) -> Acceleration {
        self.acceleration
    }

    /// Transcribe mono 16 kHz PCM. A single caller owns the model at a time.
    pub fn decode(&mut self, audio: &[f32]) -> Option<CString> {
        // Only an unprompted phrase may seed its immediate successor. No
        // feedback loop, permanent word bias or injection of whole note bodies.
        let prompt = self
            .next_hint
            .take()
            .filter(|(at, _)| at.elapsed().as_secs() < 20)
            .map(|(_, hint)| self.tokenize(&hint))
            .filter(|tokens| tokens.len() <= 24)
            .unwrap_or_default();
        let bytes = self.run(audio, &prompt, 0, 0)?;
        let text = String::from_utf8_lossy(&bytes);
        if prompt.is_empty() && self.vault.count() > 0 {
            let hint = self.vault.hints(&text);
            if !hint.is_empty() {
                self.next_hint = CString::new(hint)
                    .ok()
                    .map(|s| (std::time::Instant::now(), s));
            }
        }
        CString::new(text.trim()).ok()
    }

    /// Index a campaign vault for transcription hints and return the vocabulary size.
    pub fn set_vault(&mut self, path: &std::path::Path) -> std::io::Result<usize> {
        self.next_hint = None;
        self.vault = Default::default();
        self.vault = crate::vault::Vocabulary::read(path)?;
        Ok(self.vault.count())
    }

    fn run(&mut self, audio: &[f32], prompt: &[i32], width: i32, limit: i32) -> Option<Vec<u8>> {
        let context = self.context.as_ptr();
        let count = i32::try_from(audio.len()).ok()?;
        let prompt_count = i32::try_from(prompt.len()).ok()?;
        // Both buffers remain borrowed during whisper_full. Copy the segment
        // bytes before the next pass invalidates the native context's results.
        if count == 0
            || !unsafe {
                call_whisper_run(
                    context,
                    audio.as_ptr(),
                    count,
                    prompt.as_ptr(),
                    prompt_count,
                    width,
                    limit,
                )
            }
        {
            return None;
        }
        let mut bytes = Vec::new();
        for segment in 0..unsafe { whisper_full_n_segments(context) } {
            let text = unsafe { whisper_full_get_segment_text(context, segment) };
            if text.is_null() {
                return None;
            }
            bytes.extend_from_slice(unsafe { CStr::from_ptr(text) }.to_bytes());
        }
        Some(bytes)
    }

    pub(crate) fn text_context(&self) -> usize {
        unsafe { whisper_n_text_ctx(self.context.as_ptr()) }.max(0) as usize
    }

    pub(crate) fn tokenize(&mut self, text: &CStr) -> Vec<i32> {
        if text.is_empty() {
            return Vec::new();
        }
        let Ok(capacity) = i32::try_from(text.to_bytes_with_nul().len()) else {
            return Vec::new();
        };
        let context = self.context.as_ptr();
        let mut tokens = vec![0; capacity as usize];
        let count =
            unsafe { whisper_tokenize(context, text.as_ptr(), tokens.as_mut_ptr(), capacity) };
        tokens.truncate(count.max(0) as usize);
        let end = unsafe { whisper_token_eot(context) };
        tokens.retain(|token| *token < end);
        tokens
    }

    pub(crate) fn rewhisper_pass(
        &mut self,
        audio: &[f32],
        prompt: &[i32],
        width: i32,
        limit: i32,
    ) -> Option<crate::rewhisper::Pass> {
        let bytes = self.run(audio, prompt, width, limit)?;
        let context = self.context.as_ptr();
        let end = unsafe { whisper_token_eot(context) };
        let mut total = 0.0;
        let mut tokens = 0;
        for segment in 0..unsafe { whisper_full_n_segments(context) } {
            for index in 0..unsafe { whisper_full_n_tokens(context, segment) } {
                let mut id = 0;
                let logp = unsafe { call_whisper_token_logp(context, segment, index, &mut id) };
                if id < end && logp.is_finite() {
                    total += f64::from(logp);
                    tokens += 1;
                }
            }
        }
        if tokens >= limit {
            return None; // likely cut off mid-sentence
        }
        Some(crate::rewhisper::Pass {
            text: String::from_utf8_lossy(&bytes).trim().to_owned(),
            confidence: if tokens == 0 {
                f32::NEG_INFINITY
            } else {
                (total / f64::from(tokens)) as f32
            },
        })
    }
}

impl Drop for Whisper {
    fn drop(&mut self) {
        unsafe { whisper_free(self.context.as_ptr()) };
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
