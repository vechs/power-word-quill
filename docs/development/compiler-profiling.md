# Profile the hybrid compiler

Measure the Rust and WebAssembly stages of the [hybrid portal](shared-ui.md#run-the-hybrid-portal) separately from packaging, compression and container builds. Use the same host, power settings and tool versions throughout. Keep unrelated builds off the machine.

## Compare builds

Use the project development shell with Python 3, Node, the WASM target, the matching wasm-bindgen CLI and Binaryen. Populate Cargo's source cache first. The benchmark runs offline and creates its own disposable target for each variant. Use a fresh output directory for each experiment.

```sh
cargo fetch --locked --target wasm32-unknown-unknown
python3 scripts/profile-compiler.py --rounds 2 --output dist/performance/compiler
python3 scripts/render-flamegraph.py dist/performance/compiler/baseline-1-cold.folded dist/performance/compiler/cargo.svg --unit milliseconds --title "Hybrid build"
```

Each round uses the shipping `studio-small` profile, then ThinLTO alone and 16 codegen units alone. Even rounds reverse that order. A cold build starts with no compiled dependencies. A warm build recompiles only `quill_studio`, retaining dependencies. Both run wasm-bindgen and wasm-opt. Compare the sum of their times and Cargo's time in `measurements.jsonl`. Check Brotli quality 6 bytes alongside elapsed time and use the hashes to detect changes in the raw module, tools and generated products. Hash time measures local reads and digest computation only. It excludes cache transport.

The folded stacks aggregate Cargo unit milliseconds. Concurrent units overlap in real time. Use the matching Cargo HTML timeline to distinguish expensive dependencies from the chain delaying completion. The parser expects Cargo's `UNIT_DATA` timing report. A crate without a section breakdown retains its entire duration at the crate level.

## Nightly frontend experiment

With an installed nightly and matching WASM target, compare the default with four frontend threads. Pin the same nightly for every round and ensure its `cargo` and `rustc` are first on PATH.

```sh
rustup run nightly python3 scripts/profile-compiler.py --nightly-frontend --rounds 2 --output dist/performance/frontend
```

Only target crates receive `-Zthreads=4`. Proc macros and host build scripts retain their defaults. Compare the frontend and code generation sections separately, then check total wall time. Toolchain changes can affect both compile time and module size. Keep the nightly comparison separate from the shipping profile comparison.

## Sample rustc on macOS

Use `--sample` to add a separate diagnostic rebuild. Use `--baseline-only` to skip the profile variations. This uses the macOS sampler on the Rust process compiling `quill_portal` for up to 20 seconds at 5 ms intervals. Time spent sampling is excluded from the timing table. From the repository root run

```sh
python3 scripts/render-flamegraph.py dist/performance/compiler/rustc-quill_portal.folded dist/performance/compiler/rustc.svg --title "rustc · quill_portal · active samples"
```

Widths approximate active thread samples after filtering common blocking leaves. Functions include time in their descendants. Never sum a parent and its children. Absolute CPU seconds and scheduling delays require separate tracing.

## Linux desktop and server profiles

Download a [Compiler probes](release.md#compiler-probes) timing artifact, then convert its Cargo HTML to an SVG from the repository root.

```sh
python3 scripts/profile-compiler.py --cargo-report path/to/cargo-timing.html > build.folded
python3 scripts/render-flamegraph.py build.folded build.svg --unit milliseconds --title "Linux compilation"
```

The final Cargo unit includes the six extra linker replays. The job summary subtracts those replays from elapsed time. Use the original HTML to inspect dependencies and simultaneous work. Only Cargo units with reported sections can distinguish code generation from other compiler work.
