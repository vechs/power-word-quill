# Browser editor preview

Review a single Power Word Quill session locally in a browser. The `quill_web` crate runs GPUI and the transcript reader in WebAssembly. It uses the browser's file picker, audio player and editing controls. The desktop app still handles capture, Whisper, campaigns, ZIP transfers and integrations.

On the [shared UI branch](shared-ui.md), the reader uses the shared theme palette and edit glyph. For the account-backed server and demo, use the separate [GPUI portal build](shared-ui.md#try-the-integrated-gpui-portal).

Check the badge next to the title before editing.

| Badge | Where your changes go |
| --- | --- |
| **Local JSONL** | **Save copy** downloads a new file. Your original stays intact. |
| **Desktop share** | **Save copy** downloads a new file. Edits do not flow back to the sharing computer. |
| **Server editor** | **Save copy** is private. [Save to server](../server/readers.md#browser-editor) publishes staged changes to the session if you have edit access. |

The browser language selects the toolbar, playback choices, dialogs and status messages. PWQ leaves custom track names and transcript wording unchanged.

## Open from Power Word Quill

With one finished session selected, choose [Export → Open in Browser](../guide/library.md#share-one-session-in-a-browser). PWQ starts a temporary static server and opens a loading screen while preparing a session snapshot. Skip the build steps and **Open JSONL** below. Browser edits affect the in-memory copy only.

The default listener binds to `127.0.0.1`. The explicit local network option binds to the private IPv4 address selected by the operating system’s default route. Each share binds a free port in **49152–65535** and generates a new random URL. The listener accepts only GET and HEAD for the editor, the selected session snapshot and optional uncompressed WAV streams. It serves the separate WebAssembly module with `application/wasm` and supports byte ranges for audio seeking. It runs independently of MCP.

The release build compiles the GPUI editor once and stores its assets without compression. The desktop build records the byte ranges of the assets so PWQ serves them directly from the executable. The build strips Rust function names and producer metadata from the served WebAssembly module. The original Cargo artifact retains the function names for debugging. Browser startup overlaps the first transcript request, localisation and streaming compilation. No session-specific code is generated.

### How the hosted reader starts

- PWQ prepares a compact snapshot of visible rows. It uses a current SQLite index if available and otherwise replays the selected archive. One snapshot stays in desktop memory while the session remains selected. Reopening checks the session revision, Bin, audio option and recording locations. Each new share gets a fresh link and recording handles.
- The browser shows up to 32 rows with playback links while GPUI starts. It passes complete UTF-8 lines to WebAssembly in batches of up to 512. Search includes newly loaded rows. Editing and **Save copy** become available after the row count matches the snapshot. An interrupted download cannot be saved as a complete session.
- The desktop and WebAssembly builds compile the same Find grammar and predicates from `crates/quill_core/src/search/query.rs`. The browser evaluates the query locally against the current text. Source, the host’s calendar day and available mean confidence travel with each visible row. At first use, `search.json` supplies campaign and annotation matches and `flags.json` supplies the results of the desktop Review Queue scan. Each response follows the original visible row order, independent of filtering. A changed archive can prevent a late request. Reopen the share to refresh it.
- The edit dialog loads on the first edit. **Confidence** and **Save copy** request word data on first use. Keep the desktop share running for these features. PWQ checks the original revision before loading the words. If it has changed, reopen the session to get fresh data or save the text and edits without word data when prompted.

The browser requests audio on playback. PWQ mixes only the requested range from paired tracks or reads the corresponding microphone samples. Older mixed recordings are decoded to a temporary WAV on first use. Allow space for the decoded recording when sharing legacy audio.

## Build and serve

**With Nix** on Linux or Apple Silicon macOS, enter the development shell from the repository root. If you already have a shell open from before this change, exit it and enter again. The flake supplies Python 3, Rust with the `wasm32-unknown-unknown` standard library and the `wasm-bindgen-cli` version selected by `Cargo.lock`. Both Mac shells include these tools. Skip the rustup and Cargo installation steps.

```sh
nix develop .
```

**With rustup**, use Python 3 and the repository toolchain. Install the WebAssembly target and matching CLI once.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked --version 0.2.130
```

**Build and serve** from the repository root in your chosen shell.

```sh
./scripts/build.sh web
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist/web
```

Open [the local editor](http://127.0.0.1:8000/) in a browser with WebGPU or WebGL 2 enabled. Keep the server running until you close the page. If port 8000 is busy, change it in the command and the address. Use a trusted server that serves `.wasm` as `application/wasm`. Opening the HTML file directly can block module loading.

The build creates the standalone editor in `dist/web` and its session-free desktop bundle in `dist/pwq-web.zip`. Both include the runtime, fonts, translations and licence notices. The desktop build embeds the bundle when present. Rebuild the desktop app after generating it. The browser editor needs no media helpers or Whisper models.

The standalone editor prompts for a local file. Keep that directory free of transcripts and recordings. PWQ’s hosted mode serves session data separately, without copying it to `dist/web`.

## Review a session

1. Choose **Open JSONL** and select a completed [session feed](../reference/feed.md) up to 32 MiB. Use the public feed in the campaign directory. The editor reads a snapshot and replays corrections, manual insertions and merges.
2. Press Ctrl+F or ⌘F for [Advanced Search](../guide/search.md#search-in-a-browser). Type `?` to explore keywords. **Classification** narrows the results further.
3. Optionally choose **Open audio** and select the matching recording in a format your browser can play. Click a timestamp to seek. Playback uses recorded offsets where available, including after pauses. Entries linked to a separate source recording cannot play from the selected track.
4. Enable **Confidence** to underline uncorrected words with confidence below 65% when the feed includes matching word data. The browser displays classification names beside the dialogue. Colour vision presets remain available in [desktop Settings](../guide/settings.md). Hover to see the score. Click an underline to inspect the score and choose an alternative when one was recorded. You can also correct the wording by hand.
5. Choose **Edit** to change the speaker, actor, classification or text of a single entry. **Save** updates the in-memory copy. Foundry events are read-only.
6. Choose **Save copy** to download `transcript-copy.jsonl` before closing the tab. Reopen it in the browser to continue editing.

### Read with browser controls

Select **Text view** after the session finishes loading. This works in all three editor modes. Text view uses your browser’s fonts, which can help when the canvas is missing characters. It exposes the transcript as a named region with a heading for each speaker and actor, native buttons for editing and playback, and up to 25 matching lines at a time.

Use **Previous page** and **Next page**, or search and press Enter or Shift+Enter to move among matches. For a direct jump, enter a result number starting at 1 or a timestamp such as `4:05` or `01:04:05` and choose **Go**. PWQ focuses the nearest match by displayed time, preferring the earlier time in a tie. This uses the transcript clock even after a recording pause. Use the timestamp button on that result for playback.

**Confidence** turns uncertain words into buttons with their estimated scores. Choose one to edit that passage. Switching back to the canvas retains your search and draft. The same **Save copy** and **Save to server** rules apply in either view.

!!! warning "Treat the entire feed as private"
    The editor processes the files on your device. Keep recordings and feeds outside the served directory. When you open a public JSONL file yourself, the downloaded copy retains the original history and appends corrections, so it can contain earlier wording and entries hidden on the desktop. Review it before sharing. Never replace a desktop feed with a browser copy. The desktop archive has [separate storage](../reference/storage.md), and browser edits do not sync back.

## Verify changes

```sh
node --test tests/web/*.test.mjs
cargo test --locked -p quill_web
cargo clippy --locked -p quill_web --target wasm32-unknown-unknown --no-deps -- -D warnings
```

Run `cargo test --locked -p power-word-quill store::exports` after building the web target to exercise loopback hosting. For a repeatable startup measurement, run `cargo test --locked -p power-word-quill measure_browser_preparation -- --ignored --nocapture`. It reports time to bind, prepare a 3,600-entry transcript with four hours of synthetic audio, and reopen the unchanged snapshot. The indexed case measures a fresh snapshot with a current SQLite index and excludes index creation.

### Profile the release editor

After building the web target, run these commands with Node.js 22.12 or later and an installed Chrome or Chromium. Set `PWQ_CHROME` to the executable path if the default for your OS differs.

```sh
node tests/web/text-browser.mjs
node tests/web/recovery-browser.mjs
node tests/web/linked-review-browser.mjs
node tests/web/speech-browser.mjs --locales
node tests/web/batch-browser.mjs 3600 3
node tests/web/profile.mjs 3600 3
node tests/web/profile.mjs 36000 3
node tests/web/profile.mjs 3600 3 --audio
node tests/web/profile.mjs 36000 3 --audio
```

The Text view check verifies a correction and its preserved JSONL history in a standalone file and a temporary desktop share. Both use synthetic data with no real files or downloads.

The recovery check simulates a failed initial load, a lost save response, interrupted refresh, cancellation and explicit replacement after reconnection. It verifies that reverting a possibly saved field still requires confirmation, cancellation keeps the draft, retrying preserves the operation ID and resolving a conflict requires a separate save.

The linked review check opens an older result while a newer one is available. It then removes the requested result and checks that the editor neither opens a substitute nor writes a correction. It also checks that a delayed comparison cannot replace edits or reappear after being cleared. A third run interrupts the list and detail requests in turn, retries each manually and checks that the editor reuses its recording list.

The speech review check uses the built editor and simulated API responses. It verifies the server badge, translated controls, a narrow layout, Text view headings and button names, filtered corrections, keyboard focus, UTF-16 word selections, dirty-state protection, pause and resume across account changes, staging and the final job-bound request in each language. Omit `--locales` for a single desktop run in English. It does not test real server credentials or font coverage.

The batch review check accepts 25–12,000 suggestions and 1–10 runs. It tests jumping between suggestions, low-confidence navigation, fixing an invalid checked edit, resuming without fetching again and saving just two selected changes. It reports milliseconds to the next animation frame for opening, 21 evenly spaced jumps (median and maximum), resuming and staging. These figures include browser scheduling. They exclude worker time, audio playback, real network requests and physical display latency.

The two numbers for `profile.mjs` specify the number of synthetic rows and the number of runs. A temporary loopback site serves the release editor and a generated feed. Every run uses a new headless browser profile. The check fails on an incomplete feed, missing startup marks, incorrect search counts or eager requests for confidence, search metadata, flags or the editor dialog. It prints JSON measurements in milliseconds. Compare the median for each field on the same machine and browser.

| Field | What it measures |
| --- | --- |
| `preview` | First transcript rows inserted into the DOM |
| `firstPaint` | First line painted, or `null` if Element Timing was unavailable |
| `renderer` | GPUI renderer initialised |
| `handoff` | First batch searchable in GPUI, preview removed |
| `ready` | All rows accounted for and editable |
| `searchMedian`, `searchMax` | Time from Enter to updated result count for ten alternating phrase and combined classification searches |
| `audioReady` | Time from the explicit load to the first decoded audio frame (`loadeddata`) with `--audio` |

Add `--audio` to include a single second of generated silence in a 16 kHz mono WAV. This mode checks that no audio request arrives during startup or the search sequence. It then loads the fixture through the reader’s audio element without playing it. The readiness measurement includes the browser’s media initialisation, loopback request and initial decode. It excludes desktop mixing, access checks on PWQ Server, device playback and LAN conditions.

Startup timings begin at browser navigation. They exclude desktop preparation, process launch, real network latency and audio decoding. Search excludes the typing debounce and subsequent paint. Headless GPU behaviour can differ from a visible window. Confirm scrolling and visual continuity separately on target hardware. Avoid universal timing thresholds.

In browser developer tools, check the Performance timeline. `pwq-first-rows` records when the preview enters the DOM. Use the `pwq-first-line` element timing entry where supported to measure when text actually paints. `pwq-searchable` marks the GPUI handoff and `pwq-ready` marks the complete transcript. In Network, verify that `editor.js`, `confidence.jsonl`, `search.json` and `flags.json` arrive only on demand. Try a grouped tag filter, a chapter search and `is:flagged` in order. No request should contain the search string. Check the uncompressed module and transcript sizes separately.

Serve the release build and open a synthetic session. Check that filtering updates the count, timestamps seek to the right audio and an edit survives downloading and reopening a copy. Confirm that an incomplete feed leaves the previous session intact.
