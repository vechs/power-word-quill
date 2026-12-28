//! Replay synthetic mono f32le clips through the live gate and timed CPU decoder.
#![allow(
    unused_crate_dependencies,
    reason = "The decoder fixture inherits dependencies used by the rest of quill_core"
)]
use quill_core::{
    speech::SpeechGate,
    whisper::{Acceleration, Whisper},
};
use std::{error::Error, ffi::CString, fs, io};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let model = args
        .next()
        .ok_or("Expected a model and 16 kHz f32le files")?;
    let path = CString::new(model.as_encoded_bytes())?;
    let mut decoder = Whisper::open_with(&path, Acceleration::Cpu).ok_or("Cannot load model")?;
    for file in args {
        let input = fs::read(&file)?;
        let (words, remainder) = input.as_chunks::<4>();
        if words.is_empty() || !remainder.is_empty() {
            return Err(io::Error::other("Invalid f32le clip").into());
        }
        let samples: Vec<_> = words.iter().copied().map(f32::from_le_bytes).collect();
        let mut gate = SpeechGate::default();
        let mut packets = Vec::new();
        let names = Default::default();
        for (index, block) in samples.chunks(320).enumerate() {
            let rms = (block.iter().map(|v| v * v).sum::<f32>() / block.len() as f32).sqrt();
            packets.extend(gate.ingest(block, index as f64 * 0.02, true, &names, rms, false));
        }
        packets.extend(gate.finish(true));
        let mut segments = Vec::new();
        for packet in packets {
            let (text, timings) = decoder
                .decode_timed(&packet.samples)
                .ok_or("Decode failed")?;
            segments.push(serde_json::json!({
                "start": packet.metadata.time, "samples": packet.samples.len(), "text": text,
                "words": timings,
            }));
        }
        println!("{}", serde_json::to_string(&segments)?);
    }
    Ok(())
}
