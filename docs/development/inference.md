# Benchmark campaign intelligence

Use these measurements to distinguish planning overhead, job processing and actual inference. The fixtures generate all dialogue and audio locally. They do not open campaign archives. Neither default command needs a model, API key, cloud account or GPU.

## Measure planning and citation checks

From the repository root with the [Rust build environment](build.md) prepared, run the following offline benchmark.

```sh
cargo bench --locked --offline -p quill_intelligence --bench review
```

The first workload has 2,564 lines. The second has 32,768 lines. The benchmark checks line coverage, speaker turn boundaries, regrouping for synthesis and the mapping from model citation numbers to original lines. Each batch also receives invalid source numbers. The benchmark fails if any invalid reply passes validation. Its round-trip times cover in-process planning and parsing simulated replies. They exclude queueing, inference and the network.

## Measure the complete job path

Use macOS or Linux as an unprivileged user. Put Python 3, PostgreSQL 17's `initdb` and `pg_ctl`, and matching `quill_server` and `quill_worker` executables on `PATH`. For a checkout with dependencies already cached, build the two executables into the same target directory.

```sh
export CARGO_TARGET_DIR="$PWD/target/server"
cargo build --release --locked --offline --manifest-path crates/quill_server/Cargo.toml
cargo build --release --locked --offline --manifest-path crates/quill_worker/Cargo.toml
export PATH="$CARGO_TARGET_DIR/release:$PATH"
python3 tests/server/benchmark_inference.py
```

The benchmark starts a disposable PostgreSQL database and PWQ server. It publishes a four-hour synthetic session with 2,564 entries, requests a review and runs a fresh `quill_worker --once` for each extraction and synthesis step. The default loopback model returns deterministic example claims. The script ignores existing PWQ credentials and provider settings by default. Temporary data is removed on normal exit.

### Test a configured language model

**An explicit provider option sends synthetic dialogue to the configured endpoint and may incur charges.** Confirm the URL and account first. Configure a single provider using the [inference worker settings](../server/deploy.md#optional-inference-worker) in the shell. Use a trusted model capable of returning structured JSON. The benchmark does not load the Compose environment file.

| Command | Required environment |
| --- | --- |
| `python3 tests/server/benchmark_inference.py --provider ollama` | `PWQ_OLLAMA_URL`, `PWQ_OLLAMA_MODEL` |
| `python3 tests/server/benchmark_inference.py --provider openai-compatible` | `PWQ_OPENAI_URL`, `PWQ_OPENAI_MODEL` and, if required by that service, `PWQ_OPENAI_API_KEY` |

Both options use the configured worker context and output limits if exported. Insufficient capacity or invalid replies stop the benchmark. No fallback provider is contacted. The generated record counts and text length are fixed. The number of findings and synthesis requests depends on the model.

### Add a recording

Install FFmpeg on `PATH`. Start with 30 seconds. Allow at least 2 GB of free temporary storage for the four-hour option, plus space for any real model and its output.

```sh
python3 tests/server/benchmark_inference.py --audio-seconds 30
python3 tests/server/benchmark_inference.py --audio-seconds 14400
```

This adds a separate speech job. The benchmark streams a generated mono 16 kHz PCM recording into PWQ in bounded chunks. A four-hour file is 460,800,044 bytes. FFmpeg prepares the track and a stand-in decoder returns a fixed result. These measurements cover transfer, preparation and completion. They cannot predict Whisper performance.

To measure a local decoder, install `whisper-cli` on `PATH` or export `PWQ_WHISPER_CLI` and supply an existing local model. Add `--gpu` to allow hardware acceleration if the decoder supports it. Verify GPU use separately. The script never downloads model weights.

```sh
python3 tests/server/benchmark_inference.py --audio-seconds 30 --whisper-model /path/to/local-model.bin
```

The generated track contains tones and silence. Its decoding time can be very different from natural dialogue. Use the [speech accuracy probe](testing.md#compare-transcription-accuracy) to evaluate transcription quality.

## Interpret the final JSON

- `wall_seconds` measures review submission through completion, including polling, subprocess starts and provider network time. Initial server setup and transcript publication are excluded. The median and 95th percentile measure individual worker invocations.
- `reported_input_tokens` and `reported_output_tokens` sum counts the provider returned. They are null if none were reported and can be partial if some responses omitted usage. Verify charges with the provider.
- `upload_seconds` covers synthetic audio generation and upload. `audio_seconds_per_worker_second` divides recording duration by elapsed speech worker time.
- `scratch_peak_bytes` samples file sizes under the worker's private temporary directory roughly every 5 ms. A short peak can be missed. Database files, server storage, model weights, RAM and GPU memory are excluded.

When comparing configurations, keep the host, executable build profile and model settings fixed. Report cold and warm provider timings separately, and always identify simulated runs.
