// The C++ adapter is the boundary to ggml. All audio
// supplied here is platform-neutral mono 16 kHz PCM.
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::NonNull;
use std::time::Instant;

use crate::{rewhisper::Pass, speech::SpeechPacket, timing::Word};

#[repr(C)]
struct NativeGpu {
    backend: *const c_char,
    description: *const c_char,
    integrated: bool,
}

#[derive(Default)]
#[repr(C)]
struct NativeToken {
    start: i64,
    end: i64,
    id: i32,
    logp: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NativeChoices {
    segment: i32,
    index: i32,
    tokens: [*const c_char; 4],
}

// SAFETY: Signatures match CallWhisper.h and the bundled whisper.h.
// NativeGpu and NativeToken mirror the C adapter's call_whisper_gpu and
// call_whisper_token_data layouts. NativeChoices mirrors call_whisper_choices.
#[allow(unsafe_code)]
unsafe extern "C" {
    fn call_whisper_gpu_info(index: i32, gpu: *mut NativeGpu) -> bool;
    fn call_whisper_open(path: *const c_char, gpu_index: i32) -> *mut c_void;
    fn call_whisper_decode(
        context: *mut c_void,
        audio: *const f32,
        count: i32,
        prompt: *const i32,
        prompt_count: i32,
        beam_size: i32,
        max_tokens: i32,
        choices: *mut NativeChoices,
        capacity: i32,
    ) -> bool;
    fn call_whisper_token(
        context: *mut c_void,
        segment: i32,
        index: i32,
        data: *mut NativeToken,
    ) -> *const c_char;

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
            let mut info = NativeGpu {
                backend: std::ptr::null(),
                description: std::ptr::null(),
                integrated: false,
            };
            #[expect(unsafe_code)]
            // SAFETY: The adapter fills the borrowed struct synchronously.
            let found = unsafe { call_whisper_gpu_info(index, &mut info) };
            found.then_some((index, info))
        })
        .filter_map(|(index, info)| {
            if info.backend.is_null() {
                return None;
            }
            #[expect(unsafe_code)]
            // SAFETY: The ggml registry owns this non-null, terminated string.
            let backend = match unsafe { CStr::from_ptr(info.backend) }.to_bytes() {
                b"MTL" | b"Metal" => Acceleration::Metal,
                b"CUDA" => Acceleration::Cuda,
                b"ROCm" => Acceleration::Rocm,
                b"Vulkan" => Acceleration::Vulkan,
                _ => return None,
            };
            #[expect(unsafe_code)]
            // SAFETY: Copy the registry-owned description while the device
            // is registered. The closure only runs for non-null strings.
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

// Packet time includes breaks and is independent of how quickly the decoder
// drains the queue. Callers supplying only PCM retain the elapsed-time fallback.
enum HintOrigin {
    Untimed(Instant),
    Capture {
        voiced_at: f64,
        microphone: bool,
        speaker: String,
    },
}

impl HintOrigin {
    fn new(packet: Option<(&SpeechPacket, bool)>) -> Self {
        match packet {
            None => Self::Untimed(Instant::now()),
            Some((packet, microphone)) => Self::Capture {
                voiced_at: packet.metadata.voiced_at,
                microphone,
                speaker: packet.metadata.speaker.clone(),
            },
        }
    }

    fn applies_to(&self, packet: Option<(&SpeechPacket, bool)>) -> bool {
        match (self, packet) {
            (Self::Untimed(at), None) => at.elapsed().as_secs() < 20,
            (
                Self::Capture {
                    voiced_at,
                    microphone,
                    speaker,
                },
                Some((packet, mic)),
            ) => {
                *microphone == mic
                    && *speaker == packet.metadata.speaker
                    && (0.0..20.0).contains(&(packet.metadata.voiced_at - voiced_at))
            }
            _ => false,
        }
    }
}

/// Loaded Whisper model and its local inference state.
pub struct Whisper {
    context: NonNull<c_void>,
    acceleration: Acceleration,
    vault: crate::vault::Vocabulary,
    next_hints: [Option<(HintOrigin, CString)>; 2],
}

debug_summary!(Whisper, "acceleration" => acceleration);

impl Whisper {
    /// Automatic selection tries suitable GPUs before CPU. An explicit GPU
    /// selection only tries devices provided by that backend.
    pub fn open_with(path: &CStr, preferred: Acceleration) -> Option<Self> {
        if preferred != Acceleration::Cpu {
            for gpu in candidates(available_gpus(), preferred) {
                if let Some(model) = Self::open_device(path, gpu.index, gpu.backend) {
                    return Some(model);
                }
            }
            if preferred != Acceleration::Auto {
                return None;
            }
        }
        Self::open_device(path, -1, Acceleration::Cpu)
    }

    fn open_device(path: &CStr, index: i32, acceleration: Acceleration) -> Option<Self> {
        #[expect(unsafe_code)]
        // SAFETY: path lives through the synchronous load. A successful
        // open transfers one context to this owner, released by Drop.
        let context = NonNull::new(unsafe { call_whisper_open(path.as_ptr(), index) })?;
        Some(Self {
            context,
            acceleration,
            vault: Default::default(),
            next_hints: [None, None],
        })
    }

    /// Report the backend in use.
    pub fn acceleration(&self) -> Acceleration {
        self.acceleration
    }

    /// Transcribe mono 16 kHz PCM. A single caller owns the model at a time.
    pub fn decode(&mut self, audio: &[f32]) -> Option<CString> {
        CString::new(self.decode_timed(audio)?.0).ok()
    }

    /// Transcribe a single 16 kHz phrase with word estimates relative to its first sample.
    pub fn decode_timed(&mut self, audio: &[f32]) -> Option<(String, Vec<Word>)> {
        self.decode_with_hint(audio, None)
    }

    /// Decode a live or queued phrase. Vault hints expire on the session clock
    /// and cannot cross an input or a change of speaker.
    pub fn decode_packet(
        &mut self,
        packet: &SpeechPacket,
        microphone: bool,
    ) -> Option<(String, Vec<Word>)> {
        self.decode_with_hint(&packet.samples, Some((packet, microphone)))
    }

    fn decode_with_hint(
        &mut self,
        audio: &[f32],
        packet: Option<(&SpeechPacket, bool)>,
    ) -> Option<(String, Vec<Word>)> {
        // Only an unprompted phrase may seed its immediate successor. No
        // feedback loop, permanent word bias or injection of whole note bodies.
        // Interleaved microphone and remote packets cannot consume each other's hints.
        let source = usize::from(packet.is_some_and(|(_, microphone)| microphone));
        let hint = self.next_hints[source]
            .take()
            .filter(|(origin, _)| origin.applies_to(packet));
        let prompt = hint
            .as_ref()
            .map(|(_, hint)| self.tokenize(hint))
            .filter(|tokens| tokens.len() <= 24)
            .unwrap_or_default();
        let mut pass = self.decode_pass(audio, &prompt, 0, 0)?;
        if prompt.is_empty() && self.vault.count() > 0 {
            let hint = self.vault.hints(&pass.text);
            if !hint.is_empty() {
                self.next_hints[source] = CString::new(hint)
                    .ok()
                    .map(|s| (HintOrigin::new(packet), s));
            }
        } else if let Some((_, names)) = hint {
            // Decoding again replaces native tokens. Keep the first pass and
            // its word timings together if verification cannot recover speech.
            let names = names.to_string_lossy();
            if crate::vault::echoes_hints(&pass.text, &names) {
                if let Some(verified) = self
                    .decode_pass(audio, &[], 0, 0)
                    .filter(|alternative| alternative.plausible(audio.len() as f64 / 16_000.))
                    .filter(|alternative| !crate::vault::echoes_hints(&alternative.text, &names))
                {
                    pass = verified;
                }
            }
        }
        Some((pass.text, pass.words))
    }

    /// Index a campaign vault for transcription hints and return the vocabulary size.
    ///
    /// # Errors
    /// Returns an I/O error if the vault vocabulary cannot be read. Previous hints are
    /// cleared before indexing.
    pub fn set_vault(&mut self, path: &std::path::Path) -> std::io::Result<usize> {
        self.next_hints = [None, None];
        self.vault = Default::default();
        self.vault = crate::vault::Vocabulary::read(path)?;
        Ok(self.vault.count())
    }

    // The adapter replaces the current result set inside the opaque native context.
    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "inference requires exclusive access to the native model"
    )]
    fn run(
        &mut self,
        audio: &[f32],
        prompt: &[i32],
        width: i32,
        limit: i32,
        choices: &mut [NativeChoices],
    ) -> Option<Vec<u8>> {
        let context = self.context.as_ptr();
        let count = i32::try_from(audio.len()).ok()?;
        let prompt_count = i32::try_from(prompt.len()).ok()?;
        let capacity = i32::try_from(choices.len()).ok()?;
        if count == 0 {
            return None;
        }
        #[expect(unsafe_code)]
        // SAFETY: The model, inputs and writable choices buffer live through this
        // synchronous call. Counts above are checked against the native ABI.
        let succeeded = unsafe {
            call_whisper_decode(
                context,
                audio.as_ptr(),
                count,
                prompt.as_ptr(),
                prompt_count,
                width,
                limit,
                choices.as_mut_ptr(),
                capacity,
            )
        };
        if !succeeded {
            return None;
        }
        let mut bytes = Vec::new();
        for segment in 0..self.segment_count() {
            #[expect(unsafe_code)]
            // SAFETY: The segment belongs to the last completed decode.
            let text = unsafe { whisper_full_get_segment_text(context, segment) };
            if text.is_null() {
                return None;
            }
            #[expect(unsafe_code)]
            // SAFETY: Copy the non-null C string before the next decode
            // can invalidate the segment storage.
            bytes.extend_from_slice(unsafe { CStr::from_ptr(text) }.to_bytes());
        }
        Some(bytes)
    }

    fn segment_count(&self) -> i32 {
        #[expect(unsafe_code)]
        // SAFETY: Only queried after a successful decode on this live context.
        unsafe {
            whisper_full_n_segments(self.context.as_ptr())
        }
    }

    fn end_token(&self) -> i32 {
        #[expect(unsafe_code)]
        // SAFETY: The vocabulary lives as long as the owned model.
        unsafe {
            whisper_token_eot(self.context.as_ptr())
        }
    }

    pub(crate) fn text_context(&self) -> usize {
        #[expect(unsafe_code)]
        // SAFETY: The owned model remains live for this metadata query.
        let size = unsafe { whisper_n_text_ctx(self.context.as_ptr()) };
        size.max(0) as usize
    }

    pub(crate) fn tokenize(&self, text: &CStr) -> Vec<i32> {
        if text.is_empty() {
            return Vec::new();
        }
        let Ok(capacity) = i32::try_from(text.to_bytes_with_nul().len()) else {
            return Vec::new();
        };
        let context = self.context.as_ptr();
        let mut tokens = vec![0; capacity as usize];
        #[expect(unsafe_code)]
        // SAFETY: text is NUL terminated and tokens has capacity writable
        // elements. Neither pointer is retained by the tokenizer.
        let count =
            unsafe { whisper_tokenize(context, text.as_ptr(), tokens.as_mut_ptr(), capacity) };
        tokens.truncate(count.max(0) as usize);
        let end = self.end_token();
        tokens.retain(|token| *token < end);
        tokens
    }

    pub(crate) fn decode_pass(
        &mut self,
        audio: &[f32],
        prompt: &[i32],
        width: i32,
        limit: i32,
    ) -> Option<Pass> {
        // Bound candidate storage independently of recording length. The
        // adapter skips extra alternatives without truncating the transcript.
        let mut choices = vec![NativeChoices::default(); self.text_context().clamp(1, 1024)];
        let bytes = self.run(audio, prompt, width, limit, &mut choices)?;
        let (pieces, total, tokens) = self.token_data(&choices);
        if limit > 0 && tokens >= limit {
            return None; // likely cut off mid-sentence
        }
        let text = String::from_utf8_lossy(&bytes).trim().to_owned();
        Some(Pass {
            words: pieces.words(&text, (audio.len() / 16) as u64),
            text,
            confidence: if tokens == 0 {
                f32::NEG_INFINITY
            } else {
                (total / f64::from(tokens)) as f32
            },
        })
    }

    fn token_data(&self, choices: &[NativeChoices]) -> (crate::timing::Tokens, f64, i32) {
        let context = self.context.as_ptr();
        let end = self.end_token();
        let mut total = 0.0;
        let mut tokens = 0;
        let mut pieces = crate::timing::Tokens::default();
        let mut choices = choices
            .iter()
            .take_while(|c| !c.tokens[0].is_null())
            .peekable();
        for segment in 0..self.segment_count() {
            #[expect(unsafe_code)]
            // SAFETY: The segment index is bounded by this decode's result.
            let count = unsafe { whisper_full_n_tokens(context, segment) };
            for index in 0..count {
                let mut data = NativeToken::default();
                #[expect(unsafe_code)]
                // SAFETY: Both indices are in range and data matches the adapter's writable struct.
                let bytes = unsafe { call_whisper_token(context, segment, index, &mut data) };
                if data.id >= end || bytes.is_null() {
                    continue;
                }
                #[expect(unsafe_code)]
                // SAFETY: The vocabulary owns the terminated string. Copy the bytes
                // into Rust memory before another decode can mutate the context.
                let piece = unsafe { CStr::from_ptr(bytes) }.to_bytes();
                let alternatives = choices
                    .next_if(|c| (c.segment, c.index) == (segment, index))
                    .map(|row| {
                        row.tokens
                            .iter()
                            .copied()
                            .take_while(|p| !p.is_null())
                            .filter_map(|p| {
                                #[expect(unsafe_code)]
                                // SAFETY: The adapter fills only vocabulary-owned, terminated
                                // pointers for this decode. Copy each before the next decode.
                                unsafe { CStr::from_ptr(p) }
                                    .to_str()
                                    .ok()
                                    .map(str::to_owned)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                pieces.push(piece, data.start, data.end, data.logp, alternatives);
                if data.logp.is_finite() {
                    total += f64::from(data.logp);
                    tokens += 1;
                }
            }
        }
        (pieces, total, tokens)
    }
}

impl Drop for Whisper {
    fn drop(&mut self) {
        #[expect(unsafe_code)]
        // SAFETY: This is the unique owner of a successful native open.
        unsafe {
            whisper_free(self.context.as_ptr())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_follow_capture_time_and_attribution_even_when_decoded_together() {
        let mut packet = SpeechPacket {
            metadata: crate::speech::Metadata {
                time: 0.8,
                voiced_at: 1.,
                speaker: "Robin".into(),
                speaker_counts: Default::default(),
            },
            samples: vec![],
        };
        let origin = HintOrigin::new(Some((&packet, false)));
        packet.metadata.voiced_at = 20.99;
        assert!(origin.applies_to(Some((&packet, false))));
        assert!(!origin.applies_to(Some((&packet, true))));
        assert!(!origin.applies_to(None));
        assert!(!HintOrigin::new(None).applies_to(Some((&packet, false))));
        for time in [21., 600., 0.7, f64::NAN] {
            packet.metadata.voiced_at = time;
            assert!(!origin.applies_to(Some((&packet, false))));
        }
        packet.metadata.voiced_at = 2.;
        packet.metadata.speaker = "Taylor".into();
        assert!(!origin.applies_to(Some((&packet, false))));
    }

    #[test]
    fn prompt_retry_requires_reliable_spoken_words() {
        let pass = |text: &str, confidence| Pass {
            words: vec![],
            text: text.into(),
            confidence,
        };
        assert!(pass("Head north.", -0.1).plausible(1.0));
        assert!(!pass("[BLANK_AUDIO]", -0.1).plausible(1.0));
        assert!(!pass("Head north.", -2.0).plausible(1.0));
        assert!(!pass("The quick brown fox ran away.", -0.1).plausible(0.4));
    }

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
