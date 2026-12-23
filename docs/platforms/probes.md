# Capture and inference probes

- **Whisper acceleration.** `Auto` uses the GPU devices that the compiled Whisper backend and installed driver can expose. It tries discrete GPUs before integrated GPUs, prefers a vendor-specific backend over Vulkan within each class, and falls back to CPU. Explicit CPU, Metal, CUDA, ROCm and Vulkan selections use their requested backend.
- **Discord window or display.** Choose the Discord window if your portal supports window sharing. If sharing a display, choose the one that shows Discord and keep the voice roster or call tiles visible. Other apps can overlap the Discord window as long as they leave the speaking indicators and names visible. Speaker detection uses those pixels. Microphone and Discord playback capture are separate from screen sharing.

Run the screen picker probe from the Wayland session with Cargo. It checks that the portal can open a PipeWire video stream and then closes the session.

```sh
cargo run --locked -p quill-wayland -- --list
cargo run --locked -p quill-wayland -- --window
cargo run --locked -p quill-wayland -- --display
```

On Linux, the Whisper probe builds with Vulkan by default. It requires Cargo, CMake, a C/C++ toolchain and the Vulkan development tools, including `glslc`. Set `CALL_NOTES_WHISPER_BUILD=cpu` for a CPU-only build. A CUDA build for the GTX 1080 Ti requires a Pascal-compatible CUDA 12 toolchain with `CUDAARCHS=61`. A ROCm build for the RX 9070 XT requires a compatible HIP toolchain for `gfx1201`. Intel integrated graphics use the Vulkan build with the Mesa Intel driver when supported by the installed stack.

```sh
bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=cuda CUDAARCHS=61 bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=rocm bash scripts/probe-whisper.sh --list
```

To try automatic selection during inference, use the same build profile and supply a Whisper model and mono 16 kHz `f32le` audio. The probe reports the selected backend alongside the transcript.

```sh
ffmpeg -i sample.wav -ac 1 -ar 16000 -f f32le /tmp/quill-probe.f32le
bash scripts/probe-whisper.sh auto /path/to/model.bin /tmp/quill-probe.f32le
```
