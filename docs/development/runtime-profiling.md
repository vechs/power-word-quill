# Profile synthetic live recording on macOS

The Apple Silicon benchmark runs the release-mode desktop with a hidden GPUI window and a disposable campaign. It replaces the macOS media helper with a byte-checked fixture that emits synthetic mono speech at 16 kHz in real-time 20 ms chunks. The app uses its normal recording controls, audio worker, speech gate, Whisper, transcript and save path. No microphone, Discord share, real campaign or account is needed.

## Build and run

Use the [macOS build prerequisites](build.md), Python 3.9+, FFmpeg, the macOS Samantha voice and the small English Q5_1 model from a normal desktop build. Run from the repository root. Keep the benchmark executable separate from all packages.

```sh
bash scripts/build-mac-whisper.sh
CALL_NOTES_WHISPER_LIB_DIR="$PWD/.build/whisper-adapter" MACOSX_DEPLOYMENT_TARGET=15.0 \
  cargo rustc --locked --release --features live-whisper -p power-word-quill \
  --bin power-word-quill --target-dir .build/recording-profile -- --cfg pwq_frame_bench
python3 scripts/profile-whisper.py .build/recording-profile/release/power-word-quill
python3 tests/microphone/sample_stacks.py
```

Supply `--model PATH` and `--native DIRECTORY` for alternate model and libCallWhisper locations. The defaults are `.build/ggml-small.en-q5_1.bin` and `.build/whisper-adapter`. The fixture never accepts an audio file. Every run uses a fresh temporary preview root. Only the folded stacks, summary metrics and checksums survive. Use a new `--output DIRECTORY` for each experiment.

The default run samples CPU and Metal separately, then alternates three unsampled trials per backend. Set `--runs N` for more trials, `--backend Metal` for one backend, or `--skip-sample` to collect timings alone. Keep the Mac free of other builds. Compare cold starts separately from repeated runs. Confirm the audio hashes match between experiments.

## Read the results

```sh
cd dist/performance/runtime
python3 ../../../scripts/render-flamegraph.py CPU.folded CPU.svg --title "PWQ recording with CPU Whisper"
python3 ../../../scripts/render-flamegraph.py Metal.folded Metal.svg --title "PWQ recording with Metal Whisper"
```

- `runtime.json` records elapsed seconds from benchmark setup through save, seconds spent draining after Stop, visible rows, draw calls and a checksum of decoded text. Fixed-rate speech sets a floor for elapsed time. A short drain can mean the decoder kept up throughout recording.
- Use the median `cpu` from unsampled trials for process CPU seconds, including waited-for helpers. This can exceed elapsed time under parallel inference. Sampling itself adds overhead, so sampled trials omit CPU totals.
- Flame widths count macOS `sample` thread snapshots at a requested 2 ms interval. The converter drops common blocking leaves. Runnable, spinning and unrecognised blocked threads can still appear. Thread samples estimate where work occurs. They cannot measure scheduled CPU time, GPU execution or energy.
- The hidden window draws on a 33 ms timer. This exercises layout and text updates but excludes normal display scheduling and compositing. Use [accuracy tests](testing.md#compare-transcription-accuracy) before changing decoder settings. Three synthetic sentences cannot establish accuracy or sustained thermal behaviour during a campaign.
