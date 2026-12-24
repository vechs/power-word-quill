# Test the desktop and core

The default backend build uses the platform Documents directory and requires neither Apple frameworks nor a Whisper installation. The macOS release links whisper.cpp with Metal.

Run checks from the repository root. On macOS and Linux, include the Wayland probe with `--workspace`. On Windows omit `--workspace` to check the desktop and core only. Use `cargo test --locked -p quill_core` to test the core on its own.

```sh
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo clippy --locked --workspace --all-targets --all-features --no-deps
cargo doc --locked --workspace --all-features --no-deps
cargo test --locked --workspace
```

The documentation check validates links in the workspace APIs. The standalone PipeWire reader is built separately on Linux.

The default suites skip the disk-intensive 12-hour recording test and two integration tests that open local sockets. Run the accelerated recording check with `cargo test --locked -p quill_core twelve_hour_dual_capture -- --ignored` with at least 6 GB of temporary space. The [contributor guide](https://github.com/vechs/power-word-quill/blob/main/AGENTS.md#building-and-checking-changes) covers the MCP test and the [Foundry section](https://github.com/vechs/power-word-quill/blob/main/AGENTS.md#foundry-vtt-14) covers the optional relay fixture. After building all five targets on Apple Silicon, run `bash tests/build/check.sh` to inspect the packages. Test live capture, playback and permissions on the destination OS before relying on a build for a session.

## Verify microphone capture

After building `macos-arm64`, run these checks in the same shell. They use recorded speech, the Swift audio normalizer, the desktop's Rust speech gate and the packaged Whisper adapter. They require no microphone access or Discord call.

```sh
bash tests/microphone/check.sh
bash tests/microphone/check.sh --metal
```

[Capture and inference probes](../platforms/probes.md)

## Compare transcription accuracy

Use the same audio files, native adapter and model for both builds. The generator requires macOS with the Samantha and Daniel voices, FFmpeg and Python 3.9 or later. It creates synthetic data locally. Keep the generated files outside Git. A saved corpus can be scored again without speech synthesis.

After building the macOS adapter, run these commands from the repository root. The example uses the CPU, the microphone gate, 20 ms blocks and the timed Whisper decoder. Optional processing, vault hints, Discord attribution and Rewhisper are outside this measurement.

```sh
work=$(mktemp -d)
python3 tests/microphone/accuracy.py generate "$work/clips"
native="$PWD/.build/whisper-adapter"
model="$PWD/.build/ggml-small.en-q5_1.bin"
cargo rustc --locked -p quill_core --features whisper --example whisper-accuracy -- \
  -L "native=$native" -l dylib=CallWhisper -C "link-arg=-Wl,-rpath,$native"
cp "${CARGO_TARGET_DIR:-target}/debug/examples/whisper-accuracy" "$work/candidate"
python3 tests/microphone/accuracy.py score "$work/clips" "$work/candidate" "$model"
```

For an earlier checkout, use the same example file and its `[[example]]` declaration from `crates/quill_core/Cargo.toml`. Repeat the build and scoring commands with a different output name. Keep the same shell variables. Compare the printed model and corpus hashes. Voice versions can change the generated samples across machines.

Word error rate is the sum of substitutions, insertions and deletions divided by the total number of spoken reference words. Score each clip separately after joining its segments and ignoring case and punctuation. Missing speech counts as deletions. Check silence and noise-only clips separately for unwanted text.

### Reference run with Small English Q5_1

| Synthetic cases | Clips | Words | Errors at `fcb8642` | Errors with Earshot and pause-aware cuts |
| --- | ---: | ---: | ---: | ---: |
| Quiet speech | 4 | 19 | 19 | 0 |
| Pauses around the old six-second cut | 4 | 117 | 1 | 0 |
| Other speech, including brief replies and background noise | 20 | 259 | 3 | 3 |
| All speech | 28 | 395 | 23 (5.82%) | 3 (0.76%) |

Both runs produced zero transcript entries on the three silence and noise controls. One noise clip produced a raw `[BLANK_AUDIO]` marker in both builds, which the app discards. The remaining errors were one character name and two instances of “harbour” rendered as “harbor”. These clips exercise specific failure modes. They cannot predict accuracy for natural conversation, overlapping speakers or different languages.

A separate comparison replayed Silero 6.2.0 probabilities from whisper.cpp on the same audio. It held each result until the next 512-sample frame and kept the same audio-level checks and pause rules. At both 0.50 and 0.75 thresholds the result was also 3 word errors across 395 words. This was an experiment. The shipped detector is Earshot, and the example above tests the detector in the selected checkout.
