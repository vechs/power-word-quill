# Test the desktop and core

On macOS, run desktop tests from the repository root with
`cargo test --locked -p power-word-quill --target-dir "$(bash scripts/desktop-target.sh)"`.
The packaging, warm cache and release jobs use this same path. Each physical checkout gets its own target because the Metal renderer needs an absolute GPUI source path. Avoid sharing a plain Cargo target directory between worktrees.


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

The default suites skip the [disk-intensive recording test](#check-long-recordings) and three integration tests that open local sockets. The [contributor guide](https://github.com/vechs/power-word-quill/blob/main/AGENTS.md#building-and-checking-changes) covers the MCP test and the [Foundry section](https://github.com/vechs/power-word-quill/blob/main/AGENTS.md#foundry-vtt-14) covers the optional relay fixture. After building all five targets on Apple Silicon, run `bash tests/build/check.sh` to inspect the packages. Test live capture, playback and permissions on the destination OS before relying on a build for a session.

## Verify the PF2e creature catalogue

Run from the PWQ repository with Chrome, Node 22 or later, the pinned Rust toolchain and the connector's Python relay dependencies installed. Use a complete public PF2e v14 checkout. Never point this test at a Foundry world.

```sh
export PWQ_PF2E_SOURCE=/path/to/pf2e
export PWQ_CONNECTOR_DIR=/path/to/power-word-quill-connector
python3 tests/server/pf2e_cache.py
python3 tests/server/catalogue_parity.py
PWQ_CORPUS_FULL=1 python3 tests/server/pf2e_corpus.py
```

The first pass builds server templates in scratch storage. The second uses the connector's catalogue parser in a disposable Chrome profile and simulates the paired catalogue replies. Both copy each eligible creature into the editor, reopen it, validate the draft in the server and relay, simulate the GM review and compare the resulting Actor creation payload with its source. The browser also checks that invalid base stats are rejected. The harness substitutes synthetic text only for required action descriptions that were empty in the pack. It counts these cases separately. Unsupported components can still produce warnings.

For Lore, the comparison starts with the source NPC’s embedded items. It checks duplicate counts, names and base modifiers in the reviewed draft and exported Actor, plus the original slugs, variants, rules, proficiency, tags and icons on the Actor. The pinned run expects at least 1,842 Lore items across 1,569 eligible NPCs on each path. Four other NPCs have invalid base statistics and cannot enter the editor.

The **PF2e catalogue round trip** workflow runs on relevant pull requests, weekly and on demand against connector main. Land coordinated connector changes first. The workflow pins the public data revision and uses `PWQ_CORPUS_PINNED=1` to catch missing creatures and drops in the number of mechanics compared. Review the counts and the reasons for exclusions before updating that pin or its coverage thresholds. Do not publish the scratch documents. Keep live GM verification separate for installed module behaviour, persistence and in-game rolls.

## Check dependency usage

With nightly Rust and `cargo-udeps` installed, run `rustup run nightly cargo udeps --locked --workspace --all-targets --all-features`. This checks the host platform. Check the [browser builds](browser.md) separately when changing WebAssembly dependencies.

`cargo-udeps` 0.1.61 reports a duplicate `rustls` declaration in `quill_sync` because it counts both target configurations. Android uses Ring and other targets use AWS-LC. Keep the providers mutually exclusive. To inspect one target, run `cargo tree --locked -p quill_sync --target aarch64-linux-android -e features -i rustls` and compare it with the same command for `aarch64-apple-darwin`.

## Measure Review Queue scans

Run `cargo run --release --locked -p quill_core --example review-scale` from the repository root. The fixture creates 6,000 synthetic entries across four sessions and 100 documents containing 10,000 reference terms. It checks all 600 expected corrections on every scan, then reports the median of five scans at four-second and quarter-second intervals. Fixture creation, importing documents and UI rendering are excluded.

## Check long recordings

Use at least 6 GB of free temporary space. These tests use generated samples and disposable files. They need no microphone, Discord session, model or changes to system settings.

```sh
cargo test --locked -p quill_core -- recording::segments::tests --include-ignored --nocapture --test-threads=1
cargo test --locked -p power-word-quill -- media::backlog media::space media::tests::paused media::tests::queued_microphone media::tests::resumed_native ui::shell::tests::elapsed media::deferred
```

The accelerated dual-input recording covers 12 hours and one second of audio. Each five-minute interval includes a two-second interruption on both inputs, late buffers from the gap and a one-second remote outage before the checkpoint. At each boundary the fixture drains settled audio on the compacted clock, validates the on-disk manifest and sealed segment length, and verifies that recovery leaves the active writer alone. It checks the joined sources, exact silent ranges, the last sample, a standalone WAV rendered by the ZIP mix routine and on-demand seeks across all 144 boundaries. Only the original two tracks should remain in the session folder. The printed durations measure test execution on this machine.

The cleanup recovery test injects a stale zero-frame publication checkpoint into a synthetic solo take. Recovery must leave the original PCM untouched and successfully republish it after the checkpoint is repaired.

The shorter tests simulate a full destination during a mix and retry from unchanged sources, exercise restart after partial publication, and check pause times and space reservations. A second simulated 12-hour timeline repeatedly fills the 16-phrase decoder channel. Each burst contains 32 alternating local and remote packets, with a seven-second pause halfway through. Check all 4,608 packets for speech order, speaker evidence, capture time, compacted offsets, backlog markers and removal of temporary spill files.

The native input tests inject 144 separate bursts on each capture clock and verify one timed phrase per burst. A separate Unix helper test keeps a silent block from the previous microphone in flight across replacement and verifies that only the new helper restores the input.

Real-device overnight verification remains separate. With a disposable campaign and consent, test 12 hours or longer on each target and device combination. Check actual reconnects, sleep and wake, repeated pause and resume, backend overload, free-space warnings on a capacity-limited test volume, final consolidation and cleanup. Compare the original tracks with a ZIP exported into a separate folder. Verify playback on both sides of each five-minute boundary and open a legacy mixed recording. Keep personal recordings and identifiers out of reports.

## Evaluate table capture

Run the deterministic array regression with no USB hardware or model.

```sh
cargo test --locked -p quill_core spatial:: -- --nocapture
cargo test --locked -p power-word-quill -- media::table_check ui::room
```

The quiet-seat fixture attenuates one speaker by a factor of four during both calibration and speech. Check that the two output levels converge, that a loud onset stays below full scale and that silence and reset leave no extra gain. Check device discovery with missing format metadata, stereo, 6-channel 48 kHz and 6-channel 16 kHz inputs. PipeWire can negotiate the rate.

The table checks use generated six-channel blocks and simulated directions. They cover raw channel order, clipped or missing signals, duplicated channels, too little useful audio in one half, moving sources, cancellation, partial input and late results after an edit. The verification test compares per-seat time, silence, ambiguous onset and overlap against the live path over the same synthetic frames. They open no audio devices.

The fixture places two seats around a concave table with an off-centre simulated array. It assumes a four-centimetre square, plane waves at 343 m/s, separate harmonic bands and one common 16 kHz clock. Each seat gets three seconds of calibration. Six alternating solo turns include 5% of the other source, seeded per-channel noise and a steering reset before each turn. One silent frame precedes two seconds of equal-level overlap. A missing target must leave audio untouched. The regression compares squared error against the known clean target before and after processing. Positive dB values mean less error. Every sample counts, including steering boundaries and overlap onset.

One synthetic run attributed 75/75 solo frames to each seat, with zero unidentified frames. Beamforming reduced error by 4.57 dB against the first element. Both directions were detected in 98/100 overlapping frames. Selective Rewhisper filtering reduced error by 14.79 and 13.59 dB for the two targets. Different tone bands make separation easier than normal conversation. These results exercise DSP and the private sidecar only. They cannot establish microphone routing, speech accuracy, USB reliability or room performance.

### Physical array checklist

Real-device verification is outstanding. Use a temporary campaign and only synthetic test signals. Follow the [table setup](../guide/table.md) and log the model, firmware, OS, endpoint format, table coordinates, gain and noise conditions without device IDs.

1. Confirm six synchronous 16 kHz USB channels. Check that channels 3–6 carry four distinct raw elements by moving a test source around the array. Check for remixing, duplicate channels, discontinuities, clipping and channel swaps.
2. Compare a rectangular table and an irregular outline, each with central and off-centre placement. Calibrate each seat again. Play timed solo cues from loudspeakers at known positions, then silence, unassigned directions, paired cues with unequal levels and true overlap. Include similar bearings and a reflecting obstacle.
3. Count correct, wrong, unknown and false-active 20 ms windows separately. Compare aligned clean playback references against a single raw element and the beam output at matched gain. Measure both Rewhisper targets and an unassigned target on the same retained overlap. Confirm original playback remains unchanged.
4. Disconnect and reconnect between turns and during overlap. Record the interruption length, time to first valid buffer, channel order, health warnings, timestamps and whether stale steering leaks across reconnection. Test pause and resume. Repeat on macOS, Wayland and Windows before claiming platform coverage.

## Estimate wireless table transport

[Wireless table hardware](../guide/table.md#wireless-feasibility) is a feasibility study. The offline tool reads timing metadata only. It does not contact a device, send packets, capture audio or modify firmware.

```sh
python3 tests/array/wireless.py --self-test
python3 tests/array/wireless.py
```

Four interleaved signed 16-bit channels at 16 kHz require 1.024 Mbit/s of payload. Five milliseconds contain 80 four-channel samples, giving 640 bytes per packet and 200 packets per second. Allowing 16 bytes of sample and sequence metadata plus 28 bytes of IPv4 and UDP headers yields 1.0944 Mbit/s before authentication, encryption, Wi-Fi framing, contention and retries. Preserving 32-bit samples doubles payload bandwidth. A nominal radio rate cannot establish usable capacity.

The built-in 60-second simulation deliberately injects delay spikes, loss and a fast source clock. It yields 48 missing, 33 duplicate and 92 reordered packets. With a 30 ms first-sample deadline, 92 unique packets arrive late. A constant 50 ppm rate error would accumulate 2.16 seconds over 12 hours. These numbers describe generated inputs, with no measured wireless or hardware performance.

### Analyse lab traces

Collect a local ASCII CSV with the header below. Start a separate file per uninterrupted run. Use at most 720,000 rows per file. Keep samples, device identifiers, credentials and network addresses out of traces.

```csv
first_sample,capture_us,arrival_us
0,0,7000
160,10000,17000
80,5000,18000
320,20000,30000
```

Each row records the zero-based first sample number of a complete 80-frame packet, the capture time of that sample in microseconds and the microsecond timestamp when the whole packet arrived. Log in arrival order including duplicates. Use a monotonic capture timer independent of the sampling oscillator. Timestamps synthesized from sample numbers would conceal drift. The tool counts missing packets between the first and last observed positions. It cannot identify losses outside those endpoints. Received payload rate counts each packet once. Relative transit variation includes timer drift.

```sh
python3 tests/array/wireless.py --trace timing.csv
python3 tests/array/wireless.py --trace synchronised.csv --shared-clock --deadline-ms 30
```

Only use `--shared-clock` after independently verifying a common timebase and documenting its uncertainty. Otherwise absolute capture-to-arrival latency and missed deadlines remain unavailable. This timing includes packet assembly and excludes playout buffering, processing and transcription.

### Hardware decision

1. First prove that four simultaneous unprocessed element streams reach the ESP32-S3. Check channel order, sample width and clock edges against the USB reference using synthetic directional cues. Reject mixed, duplicated or alternating pairs. Do not infer synchrony from packet arrival.
2. Preserve the four channels as one unit through packet numbering, gap detection and rate correction. Reject stale or duplicate packets and mark gaps explicitly. Re-establish timing after every reconnect. Require authenticated, encrypted transport and explicit local recording consent before carrying any microphone audio.
3. Benchmark Wi-Fi alone, then with Bluetooth setup and control active, other traffic and variable distance. Run long enough to observe warming and drift. Record throughput, loss, reordering, timing percentiles, clock uncertainty, CPU load, battery life and recovery after an access point restart. Compare the same [array measurements](#evaluate-table-capture) over USB and wireless, including attribution after deliberate loss. No support claim is warranted without a repeatable physical comparison.

## Check recording import

With FFmpeg and FFprobe on PATH, run the synthetic import tests. The container test needs a full host FFmpeg with AAC, MP3 and Opus encoders. The reduced Mac bundle only needs to decode these fixtures.

```sh
cargo test --locked -p power-word-quill -- import::tests media::import::craig --include-ignored
```

Check preview peaks with silent, absent, full-scale and overlapping inputs. Verify that an overloaded sum is visible before the temporary WAV limits it. The recovered-room fixture uses two inputs with the same label, one starting late. Check that the individual preview skips to the chosen time, the new recording contains only the reviewed input, the original clock survives and changing the source invalidates the import.

The synthetic Craig ZIP uses the upstream [track numbering and archive layout](https://github.com/CraigChat/craig/blob/19cc55bc0237c26010663253c8f5553dbf61a9e1/apps/kitchen/cook.sh) and [metadata layout](https://github.com/CraigChat/craig/blob/19cc55bc0237c26010663253c8f5553dbf61a9e1/apps/kitchen/cook/recinfo.js). Keep track labels untrusted. Check duplicate track numbers and account IDs, traversal paths, missing metadata, changed files and staging cleanup. Run `cargo test --locked -p power-word-quill -- identity::tests` for opt-in account links, conflicts and stale settings. Confirm that changing a selection clears the checkbox and cancelling an import leaves preferences unchanged. A future self-hosted voice source would need its own explicit participant consent, stream identity, timing and revocation design. Keep the offline importer independent of voice transport and credentials.

For an end-to-end local decode on a Mac with the Whisper adapter and Small English model built, generate a short synthetic line and run the opt-in test.

```sh
say -o .build/import-test.aiff "A lantern lights the way to the river and the captain waits by the bridge."
export PWQ_IMPORT_FIXTURE="$PWD/.build/import-test.aiff"
export PWQ_FIXTURE_MODEL="$PWD/.build/ggml-small.en-q5_1.bin"
export CALL_NOTES_WHISPER_LIB_DIR="$PWD/.build/whisper-adapter"
export DYLD_LIBRARY_PATH="$CALL_NOTES_WHISPER_LIB_DIR"
cargo test --locked -p power-word-quill --features live-whisper synthetic_speech_through_whisper -- --ignored
```

In a temporary preview home, [import a recording](../guide/library.md#import-an-existing-recording). Check stream selection, offset signs, ignored names, cancellation, repeated imports, restarting and seeking. Confirm that a skipped OBS mix contributes no sound and that the source files have not changed.

## Compare archive reads

The manual **Archive benchmarks** workflow runs the growth and ZIP tests on all five native desktop runners. In GitHub Actions, select a branch, then **Run workflow**. Optionally include cold rebuilds or desktop paging. Each runner reports its commit, compiler and timings in the job summary and saves a text report for 14 days. It does not publish a build or run on a branch push, pull request or tag.

On macOS and Linux the memory column is peak resident memory. Windows samples the operating system’s [peak working set](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters) every 10 ms and once on exit. Short runs can finish before a sample is available. Missing measurements are omitted. Compare repeated runs on the same OS and architecture. Hosted runners vary in load.

Use a release build and Python 3. The driver starts with three synthetic sessions and grows the same campaign to five. Each completed session contains 1,000 six-word lines with word timings and 100 actor corrections. Adjust the binary path for a custom Cargo target directory or the Windows `.exe` suffix.

```sh
cargo build --release --locked -p quill_core --example archive-scale
python3 scripts/benchmark-archive.py target/release/examples/archive-scale
```

The default run reports medians over five disposable campaigns. It adds the fourth session all at once and refreshes the fifth as the journal grows. Finally it edits one line from the first session. Each scoped refresh includes checking the source files, updating SQLite and reading all compact rows in the affected session. Journal writes happen outside the timer. During normal live capture the desktop can append a line directly to its in-memory view. The index catches up on the next read.

### Stress test

Add `--stress` to simulate losing the cache and rebuilding at 1, 10, 100 and 200 sessions. Allow about 2 GB of available memory and 1 GB of temporary disk space. A ZIP import creates its own campaign, so a large import can also require a cold build.

Compare **raw** (direct journal replay) with **full** (indexed retrieval with all word timings). Both reconstruct the complete archive. **Cold** builds a new index and reads the first 100 compact rows once. The other modes report the median of three reads with fresh connections. Each mode runs in a separate child for memory measurements.

- **Page** reads the first 100 compact rows. **Stream** consumes the entire archive in 512-row pages and discards each page. Use the desktop benchmark below to include the navigation directory and page cache.
- **Edit** times refreshing one session and reading its last line after a new correction has been appended. **Search** finds the one edited line through the trigram index across the whole campaign.

These measurements exclude rendering, recording recovery, feed verification and provider calls. The search measurement covers candidate retrieval. The desktop still validates matches against the active search, references and visible rows.

### Measure a campaign transfer

Run `python3 scripts/benchmark-archive.py target/release/examples/archive-scale --transfer` to export and restore 5, 25 and 100 sessions. Each session has 1,000 lines with timed words, 100 corrections, a matching published feed and pre-rendered Markdown. The driver uses temporary folders and a fresh process for each operation. It checks the restored session and journal counts before deleting the fixtures.

Times cover one call to the portable ZIP writer or importer at each size. Peak memory includes the entire child process, including verification. Run several times on an idle machine before comparing changes. This test excludes audio, Markdown rendering and UI latency.

## Check native sync permissions

Use a disposable PostgreSQL cluster and the server built from the same revision. Run `tests/server/signin.py`, `replication.py` and `desktop.py` with Python. The desktop test uses a native login for publication and recovery. The separate browser fixture creates the campaign, collection defaults and shared microphone room.

When reviewing a browser account check, trace the caller before changing it.

| Operation | Boundary to verify |
| --- | --- |
| Inventory, private data and saved searches | Interactive metadata eligibility for private sections, current membership, author, copy permission and per-section grants. A limited token may still list eligible session revisions. |
| Session publication, recovery, media and document sync | Retain the existing publication, ownership, audience and copy checks. Never use a browser viewing exception to enable a download. |
| Account security, issuing devices, ownership, invitations and grants | Keep full sign-in checks independent of metadata eligibility. |
| Room administration, collection management, public links, managed processing, Foundry and MCP | Preserve each operation's separate role, grant or consent check. The sync grant does not confer administrative or delegated tool permissions. |

Test native password, provider and desktop QR sign-ins, browser QR, a manually issued token with a native-looking label and revocation on a second replica. Verify the same operation ID survives permission loss and restoration. Confirm that unrelated edits cannot repeatedly trigger denied uploads.

## Check server campaign ownership

With the matching `quill_server` and PostgreSQL tools on `PATH`, run `python3 tests/server/campaign_transfers.py`. It creates disposable data and runs two replicas. Verify that a pending offer hides the campaign, cancellation and decline restore the source, and only one racing acceptance succeeds. The original workspace owner must lose access to the campaign and its wizard. Check that other members of the destination workspace do not gain access automatically.

## Measure server publication

Use Python 3.9+, PostgreSQL 17 tools and a trusted release build of `quill_server`. Allow 3 GB of temporary disk for the example. The fixture starts a fresh Unix-socket database and a loopback-only server, creates synthetic sessions and removes them on exit. No hosted service or recorded audio is involved.

```sh
cargo build --manifest-path crates/quill_server/Cargo.toml --bin quill_server --release --locked --target-dir target/publication
export PATH="$PWD/target/publication/release:$PATH"
python3 tests/server/publication_scale.py --samples 10 --sessions 24 64 104 144 --queries
```

Add `--backup` to measure the final PostgreSQL database and a gzip base archive after all publications. The independent archive measurement excludes WAL. It cannot restore a database on its own. Repeat with `--varied` for thirteen synthetic words per line drawn from a deterministic 4,096-token vocabulary. Neither distribution represents a production corpus. Compare different compression assumptions and budget for WAL, daily copies, retention overlap and remote transfer. Keep measured archive sizes distinct from live database bytes. Allow at least 6 GiB of free temporary space for the larger run.

For a paired comparison put the baseline binary on `PATH` and add `--compare-bin /path/to/candidate/release` to the Python command. Both binaries must support the same schema. They share one disposable campaign, alternate request order and retry each other's writes. Leave room for both groups of samples and one warm-up per server before the first checkpoint.

Each session defaults to 7,200 short lines. The timer starts after the client serialises its request and stops once it has read the complete response. Compare the median and tail times for a new session, an exact retry, a stale base, a full replacement with unchanged dialogue, browser catalogue and revision catalogue. Repeat under comparable host load. With ten samples the reported p95 is the maximum.

The optional `--queries` flag requires [pg_stat_statements](https://www.postgresql.org/docs/17/pgstatstatements.html) and [pgstattuple](https://www.postgresql.org/docs/17/pgstattuple.html) in that disposable installation. Statement timings, storage and WAL metrics cover both servers together. Relation sizes include indexes. `gin_lists_reduced` groups publication times by how many of the two [GIN pending lists](https://www.postgresql.org/docs/current/gin.html) grew by fewer entries than the number of inserted lines. A reduction may reflect concurrent maintenance. Checkpoint timing, other writes and index cleanup can affect WAL and latency even when line count stays fixed.

With `--queries`, add `--gin-pending-mb 1`, `4` or `16` to explore the trade-off between frequent small cleanups and rarer long stalls in that temporary database. Compare WAL per publication and actual search behaviour before considering deployment changes. This benchmark does not measure full-text query latency.

### Compare synchronous acknowledgements

Use the same isolated host requirements with PostgreSQL 17 and allow 10 GiB of temporary space. See the [writer recovery procedure](../server/deploy.md) for quorum and access checks. Use one trusted server binary on PATH. Keep the balance flag and a multiple of six samples to alternate all three orders and their reverses.

```sh
python3 tests/server/physical_failover.py --balanced --samples 144 --lines 7200 --interval 2 --crash
```

A local Apple Silicon rehearsal on 30 December 2026 with the debug server and PostgreSQL 17.12 produced these end-to-end synthetic HTTP times. The 432 sessions had 3,110,400 dialogue lines in total. Each mode ran 144 times. Each timed request excludes the inter-request pause, database configuration reload and waiting for the preceding write to reach the standby.

| Acknowledgement | Median | p95 |
| --- | ---: | ---: |
| Local commit, asynchronous replica | 335.37 ms | 569.31 ms |
| Standby WAL flush | 345.79 ms | 636.73 ms |
| Standby replay | 350.90 ms | 667.41 ms |

After a final catch-up and forced primary stop, both servers reported ready on the promoted standby in 1,067 ms. The ordered session digest covered all 433 sessions including the seed. The revoked device remained blocked, replay returned the original receipt and a new write succeeded. A separate set of 25 shorter runs passed the same checks with 12 clean and 13 immediate stops.

These results describe one machine with Unix sockets and sequential requests. They cannot establish an availability target or explain differences smaller than the run-to-run variation. Include concurrent publication, cross-zone latency, large indexes, standby load and actual controller failover in staging. Use a matched build for comparative measurements. The release publication experiment above uses a different HTTP client and has no physical standby.

## Measure desktop paging

Run this from the workspace root with the desktop build dependencies installed.

```sh
python3 scripts/benchmark-desktop.py
```

The script creates synthetic campaigns of 5, 50 and 200 sessions with 1,000 lines and 100 corrections per session. It warms the index in a separate process and reports medians from three fresh desktop test processes per size. Use `--release` for an optimised build or `--binary PATH` to reuse a desktop test executable containing the benchmark. Compare like build profiles on the same machine.

- **Preview** measures when the first page becomes available. **Open time** includes building the navigation directory and grouping the All Sessions timeline.
- **Page** measures fetching and caching a page by ID over eight jumps. The test checks that each requested page reaches the cache and that at most 2,560 archived rows remain resident.
- **Peak memory** covers the entire test process, including jumps. Navigation metadata still grows with the archive.

This measures desktop data handling. It excludes drawing the window, playing audio, opening the Bin and building the initial index.

### Draw the transcript with GPUI

Run in a graphical desktop session. The frame benchmark builds a dedicated executable under the `pwq-frames` Cargo profile. It creates a hidden 1360 × 850 window with a temporary campaign. Normal builds have no benchmark entry point.

```sh
python3 scripts/benchmark-desktop.py --frames
python3 scripts/benchmark-desktop.py --frames --recover --stress
```

Each run opens five new sessions and then reopens them with a warm index. **Ready** measures the first draw with the full navigation directory, starting when the desktop constructor has scheduled the archive load. **Preview** appears only when the partial page was observed first. **Draw** reports the median and 95th percentile of 61 GPUI layout and paint passes that move down one row at a time. This excludes display presentation, compositor delay and GPU completion.

**Feeds** measures when background discovery and queued JSONL publication finish. **Slowest wake** measures the longest observed wait for a 5 ms timer on the UI thread, including scheduling delays. Use `--recover` to omit public feeds for new sessions and exercise journal recovery. The warm pass reuses the recovered files. Use `--stress` to add 45 sessions and then 150 more in the same temporary campaign. Growth results include indexing the new sessions. Compare the same profile, window scale and machine. Use `--release` for optimised code or `--binary` with the dedicated benchmark executable.

### Check the desktop update handoff

Run `python3 scripts/benchmark-desktop.py --frames --update-handoff` in a graphical session. The hidden window opens a disposable campaign. Ordinary **Save** should reload the campaign. **Download & Install** must save without starting another feed scan. The check exercises a stale Settings dialog, pending publication, a broken approval pipe and successful application exit. It simulates the helper’s approval pipe and leaves installed applications untouched.

## Evaluate Discord speaking events

Run the desktop attribution test with synthetic 20 ms blocks and the same speech gates used by live capture.

```sh
cargo test --locked -p power-word-quill labelled_attribution -- --nocapture
cargo test --locked -p power-word-quill media::backlog
```

Each isolated track must keep all 90 labels, including a guest and a non-ASCII name, despite duplicate frames and unrelated on-screen names. Require less than 1 ms of error on the compact recording clock. The 90 mixed phrases include equal groups of solo speech, overlap with a clear leader and exact ties. Ties must retain both names and nominate no winner. The backlog checks include a truncated spill file, order after read recovery and packet-specific clocks. These tests measure metadata handling with known inputs. They cannot predict word accuracy or establish access to any Discord API.


The desktop continues to read visible speaking rings. The [Discord Social SDK Client reference](https://discord.com/developers/docs/social-sdk/classdiscordpp_1_1Client.html) documents a separate **desktop guild voice** path. `SubscribeDiscordClientGuildVoiceChannel` requires full social access. Both `SetDiscordClientGuildVoiceSpeakingStartedCallback` and `SetDiscordClientGuildVoiceSpeakingStoppedCallback` receive a channel ID and a user ID. Their signatures include no audio or capture timestamp. The [C++ setup guide](https://docs.discord.com/developers/discord-social-sdk/getting-started/using-c%2B%2B) describes enabling the SDK and communication scopes. Presence alone is insufficient.

Keep this distinct from [SDK Call](https://discord.com/developers/docs/social-sdk/classdiscordpp_1_1Call.html) events on an SDK-managed call, joining a lobby with audio callbacks and [local voice RPC](https://docs.discord.com/developers/topics/oauth2), which needs approved partner access. The guild API is worth testing for an already selected server voice channel. Availability for this application, ordinary desktop-client delivery, DM and group calls, and timing remain unverified. Power Word Quill requests no Discord login or SDK access.

### Compare anonymous event timings

Run the offline checks and the built-in example. All example events and times are invented. These checks cannot measure Discord latency.

```sh
python3 tests/discord/attribution.py --self-test
python3 tests/discord/attribution.py
```

For an approved trial with consenting participants and synthetic speech, first verify access to the specific channel. Do not change the user's channel. Check the selected channel on each callback and discard events from any other channel. Record receipt times on the same monotonic clock as the known speech and ring observations. Test overlap, hidden tiles, mute, disconnects, resubscription and loss of events. Keep the existing visual method available. Shut down the subscription on stop.

Use `python3 tests/discord/attribution.py --trace trial.csv` with **timing metadata only**. Never include audio, account or channel IDs, names, credentials, dialogue or images. Use the ASCII header `ms,generation,source,slot,active`. Follow the example in the test file. Supply at most 100,000 ordered transitions over at most one hour.

- Start with generation 1. Use integer milliseconds from the trial start. Assign each test voice the same anonymous slot from 1 to 16 across all sources.
- For `truth`, `rings` and `callbacks`, use 1 at speech onset and 0 at offset. Use slot 0 only for an unidentified observation. Close a stale ring at its expiry.
- Mark non-overlapping evaluation windows as `phrase` with slot 0 and active 1 or 0. Close all reference speech and windows before a subscription change.
- Emit `reset` with the next generation, slot 0 and active 0. Keep the original generation on delayed observations so they can be counted and discarded. End with `end` in the current generation, slot 0 and active 0.

The report pairs each reference interval with the first unused overlapping interval from the same slot. Positive onset lag means the observation arrived late. The median and nearest-rank 95th percentile exclude missing starts. Check misses, extra starts, unpaired events, signals left active at reset or end and stale observations separately. For each phrase the longest active duration wins. The comparison excludes reference ties and counts unknown or tied observations separately from incorrect winners.

## Verify microphone capture

After building `macos-arm64`, run these checks in the same shell. They use recorded speech, the Swift audio normalizer, the desktop's Rust speech gate and the packaged Whisper adapter. They require no microphone access or Discord call.

```sh
bash tests/microphone/check.sh
bash tests/microphone/check.sh --metal
```

[Capture and inference probes](../platforms/probes.md)

## Measure Rewhisper review latency

Run this ignored probe in the default debug test profile.

```sh
cargo test --locked -p power-word-quill review_latency -- --ignored --nocapture
```

The probe builds one temporary session of 1,000 three-word entries and 1,000 private replacements. After warming the index it restores the drafts and repeatedly validates the first proposal at four queue sizes. Each size gets 40 checks. Between checks it times 100 lookups of the current words and playback offset, each with one 20 ms synthetic PCM mix. The mix column reports the 95th percentile of the per-block batch means.

On the development Mac the following single before-and-after comparison used the same debug profile. The old check loaded every entry in the session. The new one reads only the relevant indexed source with the same stale-edit protections.

| Pending proposals | Previous check p95 | Scoped check p95 | Checks over 20 ms, before → after | Mix p95 after |
| ---: | ---: | ---: | ---: | ---: |
| 1,000 | 28.30 ms | 0.71 ms | 21 → 0 | 0.0044 ms |
| 876 | 21.91 ms | 0.50 ms | 7 → 0 | 0.0045 ms |
| 100 | 26.98 ms | 0.59 ms | 13 → 0 | 0.0045 ms |
| 1 | 18.54 ms | 0.65 ms | 0 → 0 | 0.0042 ms |

Restoring all 1,000 proposals took 730 ms before and 429 ms after. The 20 ms cutoff is a comparison point. This probe excludes GPUI rendering, decoder work, saving accepted edits, operating system audio buffers and physical output. Confirm audible playback separately on each target.

### Check the review panel during playback

Run the combined probe on a graphical desktop.

```sh
python3 scripts/benchmark-desktop.py --frames --review
```

The hidden GPUI window scrolls through a disposable 1,000-line transcript while the desktop mixer reads two synthetic tracks at playback speed. Every fifth frame it validates the next proposal against the indexed archive and rotates the queue to keep its size constant. Each three-second pass times 150 blocks of 20 ms each. The no-proposal pass measures the cost of the same scrolling view without a review card.

| Pending | Update and draw p95 | Source check p95 | Longest mixer gap | Late blocks |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 11.12 ms | — | 30.31 ms | 0 |
| 1,000 | 11.42 ms | 1.35 ms | 30.00 ms | 0 |
| 876 | 11.85 ms | 1.22 ms | 29.78 ms | 0 |
| 100 | 11.60 ms | 1.36 ms | 29.91 ms | 0 |

These are single debug runs on the development Mac. A late block means the mixer missed the time a simulated consumer would have needed that block, counting from the first write. The mixer can run ahead by 120 ms, so a 30 ms gap can still leave plenty of buffered samples. Source checks are included in update and draw time. This probe omits physical playback, decoder work, display presentation and accepting or writing edits.

## Verify confidence and alternatives

Rebuild the native Whisper adapter and the desktop app together after changing the decoder interface. With a synthetic recording, use **Show confidence** in the transcript menu. Compare the highlighted span with the actual spelling, click it, choose an alternative and verify that Undo and Redo preserve the audio waypoint. In a Rewhisper batch, changing a draft must leave the saved transcript alone until approval. Test the [browser build](browser.md) separately.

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

The probe also aligns decoded words to the reference and reports **[errors, decoded words]** for words underlined below 65%, higher scores and unknown scores. Deletions have no decoded word and are counted separately. **offered_correct_spelling** counts substitutions where a complete decoder alternative matched the reference. An equally optimal alignment can assign a neighbouring error to a different word. Run `python3 -B tests/microphone/test_accuracy.py` to check the alignment logic without the speech model.

On the synthetic English corpus with Small English Q5_1, 2 of 9 underlined words and 1 of 386 higher-scoring words were wrong. One correct spelling was offered. There were no deletions or missing scores, and none of the three controls produced speech. The CPU probe took 19.27 seconds including startup on the development Mac. These figures describe one synthetic run, with corpus manifest SHA-256 `0a407f7907ef99151f912382ff38e693b69b0ed8312052af9420d6f45f70a446` and model SHA-256 `bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30`.

### Reference run with Small English Q5_1

| Synthetic cases | Clips | Words | Errors at `fcb8642` | Errors with Earshot and pause-aware cuts |
| --- | ---: | ---: | ---: | ---: |
| Quiet speech | 4 | 19 | 19 | 0 |
| Pauses around the old six-second cut | 4 | 117 | 1 | 0 |
| Other speech, including brief replies and background noise | 20 | 259 | 3 | 3 |
| All speech | 28 | 395 | 23 (5.82%) | 3 (0.76%) |

Both runs produced zero transcript entries on the three silence and noise controls. One noise clip produced a raw `[BLANK_AUDIO]` marker in both builds, which the app discards. The remaining errors were one character name and two instances of “harbour” rendered as “harbor”. These clips exercise specific failure modes. They cannot predict accuracy for natural conversation, overlapping speakers or different languages.

A separate comparison replayed Silero 6.2.0 probabilities from whisper.cpp on the same audio. It held each result until the next 512-sample frame and kept the same audio-level checks and pause rules. At both 0.50 and 0.75 thresholds the result was also 3 word errors across 395 words. This was an experiment. The shipped detector is Earshot, and the example above tests the detector in the selected checkout.

## macOS saved login

The macOS release job checks the Keychain query using an injected result. Run this from the root in a normal macOS login session. It does not read, create or unlock Keychain items.

```sh
mkdir -p .build
swiftc -warnings-as-errors platform/macos/ServerKeychain.swift tests/build/ServerKeychainTests.swift -o .build/test-server-keychain
.build/test-server-keychain
```

If a sandbox prevents LocalAuthentication from recording the no-interaction policy, run the same binary with `--expect-restricted-context` **inside that sandbox**. The test fails if PWQ attempts the lookup there. For a separate UI check, use a disposable macOS user and a test server. Verify that a second launch with the same signing identity resumes the account, locked access waits for **Recheck**, and signing out stops new requests from every view.

## Font collections

The desktop and Android lockfiles use a patched copy of [fontdb 0.24.0](https://github.com/RazrFalcon/fontdb/tree/ecb707e6096b59146b750f66a32c125a43515192) in `crates/compat/fontdb-0.24`. The patch checks the collection's offset table before either the file or memory loader iterates over faces. The crate is outside the workspace, so Desktop checks runs its tests explicitly from the repository root.

```sh
cargo test --locked --lib -p fontdb@0.24.0
```

When upstream validates the table in both loading paths, run the truncated-table regression against that release. Remove the two `fontdb_024` patches, the workspace exclusion, this local copy, the special licence packaging branch and the dedicated CI step together. Refresh both lockfiles and check desktop and Android licence bundles. Keep the separate `crates/compat/fontdb` adapter until cosmic-text no longer requests 0.23.

## Review model payloads and citations

Use synthetic evidence. Keep source IDs in the local or server mapping and include an identifier in a tool result only when the next action needs it. Review the provider request separately from the authenticated worker envelope, which carries job and lease information.

| Path | What leaves the component | Checks to preserve |
| --- | --- | --- |
| Desktop Ask on OpenAI, Claude, Gemini, Grok, Ollama, llama.cpp and vLLM | The question, roster, cast, chronological six-field excerpts and approved optional context. Follow-up sends one previous exchange. | Keep session boundaries, match numeric citations back to exact records and validate original evidence before reopening. Exclude credentials, private paths and relay IDs. |
| Session reads, search, markers, passages, roll events, statistics and roster | A requested page or aggregate. Metadata-aware reads preserve chapter, scene, roll and highlight evidence. Ask uses question-local line numbers. | Preserve natural faces, totals and rerolls. Skip die styling. Check session ownership of numbers before translating passages and pending edits. Keep corrections and highlights subject to approval. |
| Desktop Review Queue, Curate and Obsidian | Numbered dialogue plus requested references, cast, adjacent context, title hints or relevant public events. | Keep read-only neighbours outside editable targets. Scope citations to exact batches. Validate and stage files locally. |
| Notebook reads, campaign search, reference search and proposed links | Approved excerpts with navigation IDs, revision cursors or reference keys. Exact quotes support change proposals. | Require a permitted full read to cite a document. Recheck permissions, revisions and source content. Keep secrets, attachments and discussion out. |
| External desktop MCP | `read_dialogue` sends visible speech and one page revision. `resolve_dialogue` emits only requested line IDs and available private links. | Use the same offset. Reject changed pages, hidden entries and duplicate or absent positions. External clients can still explicitly request richer reads. |
| Wizard MCP | Only context approved by the campaign owner. Speech uses numbered excerpts with one version per page. Draft proposals can cite positions. | Use the same speech filter and order on read and resolution. Recheck access and version in the draft transaction. Preserve canonical UUIDs for later review. |
| Managed and workspace reviews, including synced clients | Server builds numbered batches and synthesises findings from original source numbers. Worker forwards only the model prompt and inference settings. | Reject invented or stale sources. Keep exact quotations for highlights. Check saved proposal links across batches and replicas. |
| Hybrid and classic browser range review and manual Jobs | Range review projects six fields from selected speech. A manual text job sends the user-supplied prompt verbatim. | Recheck current session and selection before submission. Never append records automatically to a manual prompt. Audio transcription is a separate, explicit workflow. |

### Synthetic measurement

The `compact_rows_keep_exact_citations_and_session_boundaries` test uses 350 short entries across two sessions. The deterministic fixture retained all six fields and recovered all 350 original pairs. The JSON evidence body fell from 71,393 to 29,447 bytes. With tiktoken 0.14.0 the counts fell from 28,308 to 8,785 tokens for `o200k_base` and from 27,966 to 8,788 for `cl100k_base`. These figures exclude instructions, tool definitions, wrappers and generated replies. Actual savings depend on line length and tokenizer.

The MCP fixture compares `read_session` with `read_dialogue` over 93 visible lines across three synthetic sessions. It selects all six matching in-character lines in reverse order, differentiating repeated quotations from table talk and similar claims. It checks corrected fields and refuses stale, duplicate, out-of-range and cross-session citations, including after moving a session to the Bin. The full and compact pages measured 18,103 and 7,057 bytes. The two token counts fell from 7,414 to 2,209 and from 7,532 to 2,299 respectively. This checks evidence retrieval and citation fidelity. It does not assess a model’s judgement.

To check both fixtures, install tiktoken in a disposable Python environment. The first run may fetch public encoding tables. The script runs the Rust tests and requires compact evidence to use less than half the original tokens for each fixture and encoding. Only synthetic fixtures emit the measured bodies and the script prints counts only.

```sh
python3 scripts/check-evidence-budget.py
```

Run the complete Rust tests and the local provider captures. The Python fixtures need local PostgreSQL tools and freshly built `quill_server` and `quill_worker` on PATH.

```sh
cargo test --locked -p quill_core -p quill_intelligence -p quill_portal
cargo test --locked -p quill_core --lib assistant -- --ignored --test-threads=1
node --test tests/server/intelligence.test.mjs
python3 tests/server/wizard_mcp.py
python3 tests/server/intelligence.py
python3 tests/server/intelligence_worker.py
```

These tests check evidence, transport boundaries and backlink correctness against synthetic responses. They cannot establish equal writing quality or inference accuracy on a live model. For a model change, compare the same synthetic prompts and decoding settings, then adjudicate factual coverage, unsupported claims, speaker attribution, conflicting testimony, correction precision and citation accuracy before rollout.

## Before tagging

Check the Desktop, Android, Server and Portal parity workflows for the intended
revision on main. Desktop checks run the workspace tests and exercise the real
desktop client against a disposable PostgreSQL server. The Android check builds
an unsigned ARM64 package, checks its manifest and runs the host fixtures.
It never receives the release signing key. Run the [Android device checks](android.md)
separately. Portal comparisons use synthetic sessions in Chrome and Firefox.
Keep the [long recording checks](#check-long-recordings) and real microphone
verification separate from ordinary CI.

## Speech and journal wire contracts

The server checks workflow runs both standalone test suites on changes to `tests/server/`. Keep the synthetic decoder, anonymous turns, recording window and exact expected completion together in `tests/server/fixtures/speech-wire.json`. Check the producer and consumer before changing this fixture.

```sh
cargo test --locked --manifest-path crates/quill_worker/Cargo.toml speech_wire_contract
cargo test --locked --manifest-path crates/quill_server/Cargo.toml speech_wire_contract
cargo test --locked -p quill_intelligence -p quill_sync journal_order_is_stable
```

The fixture is compiled only for tests. Production images stay independent. The dependency-free journal order in `quill_intelligence/src/categories.rs` also drives sync collection indices. Reordering categories changes existing colour assignments and the legacy Lore fallback.
