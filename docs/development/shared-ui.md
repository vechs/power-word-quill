# Shared UI experiment

The experiment lives on the `prototype/ui-prototype` branch. The shipping desktop is the visual reference. The existing browser editor and the server's web client remain independent launch paths. Studio and the disposable tour work without an account. The [integrated portal](#try-the-integrated-gpui-portal) also supports the authenticated server.

## 1. Audit the existing surfaces

| Surface | Current renderer and responsibility | Candidate for sharing |
| --- | --- | --- |
| Desktop | GPUI, Kit Base root and text fields, window-level picker, virtual transcript | Palette, icons, controls and Knowledge presentation |
| Browser editor | GPUI WebAssembly transcript with DOM file, search, audio and editing controls | GPUI views where text input and focus work, browser file and media integration in the host |
| Server | Classic HTML and JavaScript by default. The prototype uses a GPUI canvas. | The server and tour share Rust application models and controls. |
| Android | GPUI Mobile, separate Cargo workspace and Android platform services | Portable tokens and controls, adapted touch targets and navigation |

The desktop Original Gold dark surface uses paper `#281925`, D20 `#ffd66b` and text `#fff4dc`. The server originally used `#231721`, `#ffda76` and `#fff5df` for similar roles. Set colours through semantic roles. Keep headings distinct from compact action labels, reserve filled accent buttons for primary actions and show selection with shape or weight as well as colour. Keep icon slots replaceable, with a stable accessible action name regardless of the chosen artwork. Avoid replacing infrequent or ambiguous actions with unlabelled icons.

### Choose the smallest suitable control

[DropdownButton](https://gpui-kit.com/component/dropdown_button/) combines an action and a menu. [Combobox](https://gpui-kit.com/component/combobox/) supports searching choices. These styled components are distinct from PWQ's pinned `gpui-base` dependency. Base exposes controlled primitives such as `Select` and `Combobox` and leaves the visual elements to us.

Use a single select for a small list of values, a searchable combobox for a roster and a split button for Capture. The transcript picker in `crates/quill/src/ui/pickers.rs` constructs choices only on open and anchors a virtual list above the surrounding UI. Before migrating it, check edge placement inside sheets, long lists, rapid prefix typing, nested back navigation, focus return, Tab, Shift+Tab, Escape and the two-dimensional swatch grid. A two-choice picker needs the same keyboard checks as a large one.

### Data boundaries

The host owns credentials, access checks, transport, files, storage and effects. Pass only permitted entries to a view. Rebuild the view when identity or campaign changes. Never send hidden data and rely on a rendering filter. A view owns selection and transient drafts. A reusable component receives its label, glyph, state and action. Keep application-specific styling and graph rendering in local crates so they can be iterated on without a GPUI fork.

The [GPUI Kit mobile guide](https://gpui-kit.com/docs/mobile/) covers mobile integration. PWQ's Android build pins the published GPUI runtime and the desktop patches GPUI to a vendored revision. Check that each binary resolves one runtime. Matching version numbers alone do not guarantee compatible Rust types across package sources.

## 2. Share the visual language

`quill_design` resolves named and custom colours, high contrast, type sizes and spacing. It also exposes CSS variables and named SVG glyphs. The host chooses the theme and handles platform discovery. The same roles now drive the desktop and the browser transcript preview on this branch. Keep the action name stable when swapping the SVG in a button.

## 3. Compose controls around Kit

`quill_ui` supplies reusable GPUI buttons, tabs, checkbox, select styling and a graph neighbourhood. The graph takes display nodes and callbacks. Its caller decides what an edge means and where a click leads. The desktop retains its specialised menu interactions. The Android colour vision picker exercises a Kit select and popup with touch-sized controls. Verify touch and focus on a device before adopting it elsewhere.

## 4. Inspect controls in the gallery

Run `cargo run --locked -p quill_gallery` from the repository root. Explore themes, controls, icons and the example graph without opening a campaign. On a Mac, `cargo run --locked -p quill_gallery -- --check` exercises layout, scaling, contrast themes and keyboard selection in a hidden window. These checks cover geometry and interaction.

### Compare native gallery screenshots

On macOS run the following from the repository root. The optional `screenshots` feature uses GPUI's own Metal render target in a hidden window. It reads only the synthetic gallery. No desktop capture permission or campaigns are involved.

```sh
bash tests/studio/gallery.sh
```

The script renders two runs and compares the decoded pixels for Original Gold at 100%, the light Board at 125% and a high-contrast Graph at 125%. It also verifies that substituting a different frame fails. Two runs check repeatability. To catch visual regressions across commits, inspect the PNGs first and pass a previously approved directory as the baseline.

```sh
bash tests/studio/gallery.sh dist/gallery/run.EXAMPLE/current
```

Replace the example directory with the one printed by the earlier run. Use the same OS, installed fonts, display and scale. The check writes to a fresh directory and fails on missing images, dimension changes or pixel differences. Compare the saved frame with its reference before approving intentional changes. Keep machine-specific images out of Git.

## 5. Separate Knowledge from storage

`quill_views` projects a synthetic campaign or a wrapped demo snapshot into presentation state. It indexes entries by ID, orders the timeline and precomputes incoming and outgoing links. The Studio host uses the same GPUI view on native and web. Journal, Board and Timeline use virtual lists. Graph shows the selected entry's immediate connections. Transfer demonstrates a temporary copy with a link to its source.

Run `cargo run --locked -p quill_studio --example knowledge`. Try searching, following a link, creating a draft and copying an entry. Changes live in memory and disappear when the preview closes. The server snapshot test runs read-only and disables edits and transfers. Authorisation stays with the host and server.

## 6. Build and test the WebAssembly preview

Use the Rust WebAssembly target and matching wasm-bindgen CLI from the [browser guide](browser.md). The optional optimised build also needs Binaryen's `wasm-opt` on PATH. Run the commands from the repository root.

```sh
./scripts/build-studio.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist/studio
```

Open the loopback URL. This serves only the generated synthetic preview. Stop the preview server before running the automated comparisons. They start their own loopback servers. The tests use Node 24 and fresh headless profiles. Set `PWQ_CHROME` or `PWQ_FIREFOX` to override browser paths. Put geckodriver on PATH for Firefox. Set `PWQ_SERVER` to an existing server executable to skip the server build.

```sh
cargo build --locked --manifest-path crates/quill_server/Cargo.toml --target-dir target/server
./scripts/build-studio.sh --small
./scripts/build-studio.sh --oz
node tests/studio/compare.mjs 5 studio
node tests/studio/compare.mjs 5 studio-small
node tests/studio/compare.mjs 5 studio-oz
node tests/studio/scale.mjs
node tests/studio/cache.mjs 5
node tests/studio/cache.mjs 5 --firefox
```

The comparison saves synthetic screenshots in `dist/<variant>-checks/`. It also exercises a read-only snapshot from the server's demo-only mode. The cache test uses the optimised build by default. Append `--release` to measure the ordinary release build.

## 7. Measure before migrating

### Brotli and versioned assets

These are medians from five fresh profiles per client and browser on Apple Silicon, with a 1360 × 850 viewport. Each profile made a cold visit followed by an ordinary navigation in the same tab. Each time, the driver opened Graph and checked for eight neighbours. Times start at navigation and include two animation frames after the target state appears. Graph times include the first view and the automated click. The existing demo opens Transcript and Studio opens Journal. Compare Graph within a browser for the closest common task.

| Browser and client | Cold first view | Repeat first view | Cold Graph | Repeat Graph |
| --- | ---: | ---: | ---: | ---: |
| Chrome 159, existing demo | 61.5 ms | 31.5 ms | 109.1 ms | 81.4 ms |
| Chrome 159, GPUI | 224.5 ms | 98.9 ms | 307.2 ms | 182.0 ms |
| Firefox 153, existing demo | 1,447 ms | 40 ms | 1,472 ms | 57 ms |
| Firefox 153, GPUI | 1,524 ms | 219 ms | 1,582 ms | 252 ms |

Chrome used DevTools and Firefox used WebDriver. Fresh-profile startup and automation affect the measurements, especially in Firefox. These are readiness proxies on loopback. They exclude real network latency, accounts, production server work and any comparison of pixel-level presentation times.

| Response body bytes, both browsers | Cold | Repeat | Static bytes on repeat |
| --- | ---: | ---: | ---: |
| Existing demo | 125,879 | 1,019 | 0 |
| GPUI | 3,336,088 | 3,815 | 0 |

The benchmark host serves the actual demo bundle and the Studio build under the same delivery policy. It precompresses text and WASM with Brotli quality 6, varies by Accept-Encoding and uses `application/wasm`. It hashes each static file independently and gives the resulting URL `Cache-Control: public, max-age=31536000, immutable`. HTML uses `no-cache` and is served again on every visit. These measurements cover standalone Studio. The integrated portal below has a separate asset cache and keeps HTML uncached.

Server logs count response bodies, excluding headers. The existing tour embeds sample data in JavaScript. Studio fetches a separate `private, no-store` snapshot. Its repeat visit transferred 423 bytes of HTML and 3,392 bytes of JSON. A third visit in one profile per browser picked up a fourteenth entry with 3,834 bytes in total and no static requests. This tests freshness independently of a build. It does not measure disk persistence after restart, cache eviction, a forced reload, offline access or compiled code reuse.

### Size and memory

In a separate uncompressed Chrome comparison, the Rust size profile used size optimisation, fat LTO, one codegen unit and aborting panics. Binaryen 133 applied a further optimisation pass.

| Build | WASM bytes | First view | Graph | Subsequent tab switch |
| --- | ---: | ---: | ---: | ---: |
| Release | 14,463,247 | 230.2 ms | 313.3 ms | 82.8 ms |
| Size profile | 11,349,261 | 237.7 ms | 312.6 ms | 83.0 ms |
| Size profile plus Binaryen -Oz | 9,937,994 | 200.6 ms | 272.4 ms | 82.9 ms |

All three builds reported 10 MiB of WASM linear capacity at the first Graph and 10.75 MiB after nine switches. In the release stress test with 10,013 entries, capacity held at 19,070,976 bytes through ten cycles of tab changes and draft cancellation. A final search returned the expected single entry. [Linear capacity](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/buffer) excludes JavaScript, graphics buffers and browser overhead. A flat reading cannot rule out leaks inside an allocated heap.

Both WASM hosts already use single-threaded GPUI. The observed initial stack pointer was 1 MiB. The experiment retains the default allocator and native pixel scaling. At scale factors 1, 1.5 and 2, the canvas needs about 4.6, 10.4 and 18.5 MB respectively for a single RGBA8 surface. These estimates exclude additional buffers and textures. Test scaling and pointer coordinates together before trying a resolution cap.

### Adoption decision

Keep the lightweight web shell available during the full portal trial. Keep asset URLs stable across content changes. A normal [HTTP cache](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cache-Control) suffices for static files. A browser may also [cache compiled WASM](https://v8.dev/blog/wasm-code-caching). A full navigation still creates a new runtime and renderer. For live updates, keep the view mounted and feed it authorised changes since the last snapshot, with a fresh snapshot on gaps. Clear view state on logout, access revocation or campaign change. These incremental updates remain future work.

## Try the integrated GPUI portal

The portal starts with a native browser form and renders the signed-in workspace and disposable tour on a GPUI canvas. The classic client remains the default when `PWQ_PORTAL_DIR` is unset. For a local comparison, use a fresh development database and synthetic content.

### Build and run

Use the WebAssembly toolchain above, Node 24 and Binaryen. Build the server separately from the desktop workspace.

```sh
./scripts/build-studio.sh --portal
cargo build --locked --manifest-path crates/quill_server/Cargo.toml --target-dir target/server
export PWQ_PORTAL_DIR="$PWD/dist/portal"
PWQ_LISTEN=127.0.0.1:8711 target/server/debug/quill_server --demo-only
```

Open [the demo](http://127.0.0.1:8711/demo) and enter `demo` in both fields. Edits stay in this tab and reset at the half hour. The standalone demo needs no database, worker or administrator password. Use [the classic tour](http://127.0.0.1:8711/demo?classic=1) to compare.

For the account-backed service, configure the usual test database, media directory and first administrator password in another terminal. Run the following from the repository root.

```sh
PWQ_PORTAL_DIR="$PWD/dist/portal" PWQ_LISTEN=127.0.0.1:8710 target/server/debug/quill_server
```

Open [the portal](http://127.0.0.1:8710/) or [the classic client](http://127.0.0.1:8710/?classic=1). Use the classic link on the loading screen if WASM fails. Restart the service after a rebuild. An incomplete asset directory prevents startup.

### What runs where

- Rust in `quill_studio/src/portal` handles layout, navigation controls, dialogs, editing, cards, boards, timelines and graph presentation. It uses the shared palette, glyphs, controls and graph layout alongside Kit input and slider state.
- `quill_portal` owns navigation, forms and actions for sign-in, invitations, workspace access, notebooks, libraries, transfers, session review and jobs. It has no GPUI dependency. The tour uses the same actions against a synthetic Rust data source. The browser commits a tour edit to tab storage before Rust reports success.
- GPUI receives Rust presentation values directly. The browser accessibility tree and visible reading view come from these same values. JavaScript does not project an independent application into GPUI. Each action handle belongs to a rendered control. Switching pages or closing a form retires its handles. The model checks the workspace and request context before accepting a response. Server permissions remain authoritative.
- Use `command`, `caption`, `sheet` and `labelled` for fixed messages from the server language catalogues. Use `button`, `text`, `dialog` and `label` for dynamic names and document content. Missing translations use English.
- JavaScript starts WASM and provides browser services, including same-origin network requests, cross-tab messaging, Web Crypto, tab storage, IndexedDB, timers, files and media. The separate classic client loads only on the fallback path. File choosers and download links are created on demand.
- The server reads the public WASM, JavaScript and CSS assets and optional Brotli copies at startup. Each asset group has a version hash. Only versioned static assets get a one-year immutable cache policy. HTML and private API responses keep `no-store`.
- Large sessions, keyboard and assistive technology support, live provider sign-in, recording and worker execution need further validation before enabling this by default. The browser smoke test covers a synthetic demo and a password login on a temporary server.
- The [single-session editor](browser.md) remains a separate target. Its browser file and playback controls do not depend on this portal.

### Shared controls and browser access

- The shell uses shared navigation, Knowledge page order and glyphs. The host supplies permitted destinations. A shared page definition does not grant access to a feature.
- Transcript pages show up to 64 lines at a time. Direct jumps locate the relevant page. Speaker turns, tag colours and sticky notes use shared presentation rules. Desktop keeps its continuous virtual list.
- Notebook uses shared formatting actions and UTF-16 selection handling. Check the document type, audience and destination before saving. The demo saves only temporary changes. Each host owns its editor, persistence and permission checks.
- Use the graph inspector to follow incoming and outgoing links. Narrow screens stack content so you can inspect a connection without a permanent side panel.

The browser handles sign-in fields and password completion before GPUI starts the renderer. In the workspace, Tab to the reading control and press Enter to switch to visible HTML. Use it again to return to GPUI. Rust creates the browser elements via web-sys and wasm-bindgen. Closing a dialog returns focus to the action that opened it. Test keyboard access and announcements with a screen reader on each browser before rollout.

#### Navigation and rendering

The server and demo render campaign tabs, Knowledge subpages and library destinations using [HTML-in-Canvas](https://developer.chrome.com/docs/web-platform/html-in-canvas) when the browser supports it. The host gives the navigation its own 2D canvas and leaves the main graphics context with GPUI. GPUI reserves the measured height below its header and notices. The browser remeasures when buttons wrap, and adjusts the backing resolution when the display scale changes.

The Rust renderer creates one set of accessible buttons. Firefox and other browsers missing the drawing APIs use ordinary HTML in the same position. Forced colours, an oversized drawing surface, a lost 2D context or failed initial paint also use HTML. This fallback keeps the GPUI workspace open. The separate classic link remains available if the whole WASM application fails. See the [GPUI Kit web guide](https://gpui-kit.com/docs/webassembly/) for setup and the [drawing examples](https://html-in-canvas.dev/) for the browser API.

Switching tabs or using Back and Forward within a workspace keeps the same document, GPUI canvas and WASM instance. Rust checks that the destination is still permitted before changing the page. Browser history holds a static page name and document-local counters. It cannot restore another workspace or a signed-out session. When a modal is open, close it before going back. The browser keeps the draft and the previous history entry intact.

A reload starts a new runtime. External identity providers, the separate single-session editor, sign-out and the demo expiry boundary can still navigate away or reload. A link to the server opens the usual landing page. History entries do not create shareable document URLs.

### Verify changes

Run these from the repository root after both builds. The PostgreSQL test requires PostgreSQL tools on PATH and an unprivileged Unix account. It creates a private cluster on a temporary Unix socket and checks persistence across two fresh Chrome profiles. Omit `--postgres` for demo-only coverage.

```sh
cargo test --locked -p quill_portal
node tests/studio/notebook-host.mjs
node tests/server/microphone-browser.mjs
node tests/studio/portal.mjs --postgres
node tests/studio/portal-access.mjs
node tests/studio/portal-access.mjs --firefox
node tests/studio/portal-navigation.mjs
node tests/studio/html-canvas.mjs
```

The navigation check uses the compiled portal and exercises the actual buttons, fallback, keyboard activation, draft protection and context loss recovery. The last command is an isolated drawing fixture that tests a forced fallback and high pixel density.

### Compare the integrated portal with classic

Use the integrated portal benchmark for the server UI. The earlier Studio benchmark opens a standalone Journal with different data. Build the portal and server first. Set `PWQ_SERVER` if the executable is somewhere other than `target/server/debug/quill_server`. Firefox requires geckodriver on PATH.

```sh
node tests/studio/portal-perf.mjs 5
node tests/studio/portal-perf.mjs 5 --firefox
```

Each round uses a fresh browser profile per client, opens the synthetic demo transcript and visits Graph. The next two visits use the same tab and HTTP cache. Both clients get Brotli and immutable versioned assets through the test host. The test fails if a repeat visit downloads an already requested immutable asset again. A deferred image can appear for the first time on a later visit. The capacity probe instruments only the benchmark copy of the WASM loader.

Use temporary loopback servers for the Chrome checks with real response headers and synthetic data. Both commands below require PostgreSQL tools. Without `--isolated`, the direct benchmark expects local test servers at `http://127.0.0.1:8710/` and `http://127.0.0.1:8711/demo`.

```sh
node tests/studio/portal-direct.mjs 5 --isolated
node tests/studio/portal-review.mjs
node tests/studio/portal-lifetime.mjs
```

Read the visit records in `dist/portal-perf/`. Times measure navigation to two animation frames after each view's readiness signal. They include browser automation delays. Compare clients within the same browser. After 650 ms the harness samples the dedicated browser process tree. On macOS use the summed physical footprint in MiB. RSS can double-count shared pages. WASM capacity is already part of the process and does not indicate live allocations.

Inspect the synthetic captures in `dist/review/` and the printed Chrome accessibility roles. Check the selected page in every screenshot after layout changes because GPUI clicks use viewport coordinates. Include keyboard, screen reader and narrow viewport checks before switching the default.

Keep a copy of the approved `dist/portal-perf` directory outside the output path before rerunning. Compare at least five rounds on the same hardware and browser versions with `node tests/studio/portal-regression.mjs path/to/approved/portal-perf`. Review failures for load time, memory, static cache reuse and response sizes. The lifetime check runs on Chrome and Firefox. Pass `--chrome` or `--firefox` to run just one. Each browser alternates Transcript and Notebook 20 times within a page, then repeats the experiment with fresh document navigations in a separate profile. It samples memory every five steps and again after five seconds idle. Read `lifetime/chrome.json` and `lifetime/firefox.json` for the timings and memory samples. A single series cannot establish a leak.

The mounted timer starts at button activation. The full navigation timer starts at the new document’s time origin and includes the driver’s switch to Notebook on alternate visits. Both stop two frames after the selected tab becomes active. The test verifies the original GPUI canvas and one WASM start across tab switches and nested Knowledge history traversal. The optional 2D canvas is checked separately from GPUI.

## Run the hybrid portal

Build the server as above. The hybrid portal uses the same account and demo endpoints as the full GPUI prototype. To run the disposable demo, use the following commands from the checkout root.

```sh
./scripts/build-studio.sh --hybrid
PWQ_PORTAL_DIR="$PWD/dist/hybrid" PWQ_LISTEN=127.0.0.1:8711 target/server/debug/quill_server --demo-only
```

Open [the demo](http://127.0.0.1:8711/demo) and use `demo` for both fields. For the account service, set the same directory when starting the configured test server without `--demo-only`. Restart after rebuilding. Use `dist/portal` to compare the full GPUI build or unset the variable for classic. The classic escape link also works with `?classic=1`.

### Keep the two renderers aligned

The hybrid shell runs the Rust controller and presents its authorised controls as native HTML. Sign-in, workspace management, Transcript, Notebook, Journal, Board and Timeline work without a GPU runtime. Both builds share Rust definitions for actions, field kinds, graph layout, Knowledge cards, theme values and icon choices. The host handles browser I/O. Keep grants, server responses and storage decisions out of the skin. Change colours and dimensions in `quill_design` and regenerate the CSS through the build script. Add shared icons to the Rust catalogue.

Opening Graph loads a separate versioned GPUI module. The browser keeps the module mounted for later visits within the document. Leaving Graph clears its active data and invalidates old actions. Native buttons remain available during loading, on keyboard focus, below 560 pixels of graph width and after a delivery or GPU failure. A cached module can still require initialisation after a full page reload. The server negotiates Brotli and uses immutable asset URLs while account data stays out of the static cache.

Build both variants, start with clean browser profiles and use the same browser tools as the portal tests above. PostgreSQL tools must be on PATH for the persistence check.

```sh
node --test tests/studio/portal-pixels.test.mjs
node tests/studio/hybrid-workflows.mjs --postgres
node tests/studio/hybrid-graph.mjs
node tests/studio/portal-parity.mjs
node tests/studio/hybrid-perf.mjs 5
```

The Portal visual parity workflow checks the dependency boundary and compares Transcript, Journal, Board, Timeline, Notebook and Graph in Chrome and Firefox. It checks accessible controls, glyphs, overflow, colour coverage and layout. Review the paired synthetic captures in `dist/portal-parity` or the CI artifact. Text shaping and line wrapping can differ. Compare both renders against the intended design because a shared regression can affect both equally.

### Compare cold and cached visits

The following medians come from five rotating rounds per build on Apple Silicon macOS 27.3, using Chrome 159 and Firefox 153.8 on loopback. Each fresh profile opened the same synthetic Transcript automatically. The second visit reused its cache after opening Graph, switching to Board and returning to Graph. The benchmark waits for the view's readiness signal and two animation frames. This measures a usable demo screen with no manual login time. The first byte column starts at the initial HTML response to isolate rendering from variable profile startup delays in Firefox.

| Browser | Build | Cold (ms) | From first byte (ms) | Repeat (ms) | Initial (MiB) | Graph open (MiB) | Repeat initial (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Firefox | Classic | 1544 | 91 | 40 | 982 | 1020 | 1001 |
| Firefox | Full GPUI | 1573 | 335 | 281 | 1320 | 1407 | 1499 |
| Firefox | Hybrid | 1346 | 94 | 40 | 999 | 1365 | 1351 |
| Chrome | Classic | 48 | 47 | 49 | 480 | 488 | 502 |
| Chrome | Full GPUI | 323 | 321 | 132 | 557 | 562 | 575 |
| Chrome | Hybrid | 79 | 78 | 48 | 490 | 575 | 557 |

The initial Brotli WASM transfer fell from 3,981,457 bytes to 322,376 bytes. Graph adds 2,564,943 bytes on demand. Both WASM builds transferred zero WASM bytes on the cached visit. The hybrid Graph took 207 ms in Firefox and 127 ms in Chrome on first use, then 29 ms and 58 ms respectively when revisiting within the document. The hybrid test waits for the GPUI graph draw signal. The other builds signal graph readiness through their controls.

Memory includes the physical footprint of the entire isolated browser process tree, sampled after a settling delay. Compare within each browser. GPU allocations can persist after leaving Graph or reloading. These results describe the demo on this machine and exclude network latency to a remote server. The raw measurements are under `dist/hybrid-perf/`.
