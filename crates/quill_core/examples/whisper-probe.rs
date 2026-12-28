//! Probe the available Whisper devices and inference backend.
#![allow(
    unused_crate_dependencies,
    reason = "The device probe inherits dependencies used by the rest of quill_core"
)]

use quill_core::whisper::{available_gpus, Acceleration, Whisper};
use std::{error::Error, ffi::CString, fs, io};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() || (args.len() == 1 && args[0] == "--list") {
        println!("Auto\nCPU");
        for gpu in available_gpus() {
            println!("{} · {}", gpu.backend.label(), gpu.name);
        }
        return Ok(());
    }
    let [backend, model, audio] = args.as_slice() else {
        return Err(io::Error::other(
            "Usage: whisper-probe --list | <backend> <model.bin> <mono-16k.f32le>",
        )
        .into());
    };
    let backend = match backend.to_str() {
        Some("auto") => Acceleration::Auto,
        Some("cpu") => Acceleration::Cpu,
        Some("metal") => Acceleration::Metal,
        Some("cuda") => Acceleration::Cuda,
        Some("rocm") => Acceleration::Rocm,
        Some("vulkan") => Acceleration::Vulkan,
        _ => return Err(io::Error::other("Use auto, cpu, metal, cuda, rocm or vulkan.").into()),
    };
    fs::File::open(model)?;
    let input = fs::read(audio)?;
    if input.is_empty() || input.len() % 4 != 0 {
        return Err(io::Error::other("Provide nonempty 16 kHz mono audio in f32le format.").into());
    }
    let samples: Vec<_> = input
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect();
    let model = CString::new(model.as_encoded_bytes())?;
    let mut whisper = Whisper::open_with(&model, backend).ok_or_else(|| {
        io::Error::other(format!(
            "Could not open the Whisper model using {}.",
            backend.label()
        ))
    })?;
    eprintln!("Whisper backend: {}", whisper.acceleration().label());
    let transcript = whisper
        .decode_timed(&samples)
        .ok_or_else(|| io::Error::other("Whisper failed to decode the audio."))?;
    println!("{}", serde_json::to_string(&transcript)?);
    Ok(())
}
