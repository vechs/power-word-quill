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
