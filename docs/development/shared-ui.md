# Shared UI experiment

The server image defaults to the [hybrid portal](#run-the-hybrid-portal). The full GPUI portal remains an opt-in build. The shipping desktop is the visual reference. The existing browser editor and the server's web client remain independent launch paths. Studio and the disposable tour work without an account. The [integrated portal](#try-the-integrated-gpui-portal) also supports the authenticated server.

Run `node tests/studio/transfer-browser.mjs --firefox` to exercise private → workspace → campaign promotion, including scoped search, cleared filters and destination audience checks. Inspect the two-width Chromium captures under `dist/review/transfer/`. Run `node tests/studio/billing.mjs --firefox --capture` to check the managed plan comparison shortcut, pricing and automatic refresh with a synthetic catalogue. The comparison moves focus to a heading and never opens a billing session. Run `node tests/studio/session-playback.mjs` for real silent playback at both widths and verify that source-specific names follow the selected track.

Run `node tests/studio/layout-review.mjs --matrix` (320 through 1920 logical pixels) with the rebuilt server and hybrid portal to capture wide and phone-sized views under `dist/review/layout/`. The fixture uses a temporary database, two silent tracks and a single synthetic queue entry. It checks the active phone destination and its menu item, the recording selector, and both collapsed and expanded worker settings. A second API client creates the job while the page is open. Verify it appears before the idle fallback fires, with no manual action. The sweep covers the authenticated routes, demo and classic fallback and checks mobile Knowledge toolbar alignment. Inspect the captures as well as `checks.json`, which covers horizontal viewport overflow, missing button names, duplicate controls, toolbar overlaps and vertical clipping. The matrix covers 320, 360, 390, 768, 1024, 1360 and 1920 CSS pixels.

Run `node tests/studio/quick-navigation.mjs` and `node tests/studio/access-preview.mjs` to exercise the destination picker and session audience preview. Compare the phone and desktop captures under `dist/review/`. Check that each destination has a glyph and that previewing a grant leaves the saved audience unchanged.

Check Notebook audience changes with `node tests/studio/publication-preview.mjs --firefox` against the rebuilt server and hybrid portal. The temporary roster includes one reader gaining access, one losing it and one keeping it. Inspect the 390 and 1360 pixel screenshots in `dist/review/`. Cancel must leave the revision and audience untouched. Check `map-table-*.png` for markers, column headers and no duplicated coordinates. Check `links-*.png` for related entries above the body editor.

Use `node tests/studio/compact-review.mjs` after the hybrid build for synthetic 360 × 844 and 390 × 844 viewports at 1.25 device pixel ratio in Chrome and Firefox. The fixture measures the selected Board labels and checks a minimum 44 × 44 CSS pixel target for compact Board actions, clears Journal and Graph filters with Enter and checks search focus. Review the screenshots in `dist/review/compact/`, including the German locale and forced colours pass in Chrome. Add `--locales` for the seven-catalogue forced-colours sweep of Sessions, Notebook, Journal, Board and Graph. The sweep checks one-line primary tabs, secondary actions on a separate row, labelled compact controls and translated relationship chips. The Firefox fixture uses WebDriver BiDi for these phone sizes because resizing the outer desktop window can leave a wider viewport.

After building PWQ Server, run `node tests/studio/classic-sessions.mjs` to check the classic phone session picker, focus restoration, wide sidebar and isolated demo in Chrome and Firefox. Use separate browser profiles for the authenticated server and demo.

Keep the campaign picker and authorised destinations in the browser shell on Security, Preferences and both administration pages. Keep full-width phone dialogs scrollable with a reachable close action, including at short viewport heights. Use `quill_design::navigation::CampaignLink` for the responsive tab order. Keep the campaign visible while a profile draft is dirty, but require Save or Cancel before navigating away, including through browser history. Check both widths, missing transcript grants and offline Preferences.

Use **Quick navigation** from the header or phone menu, or press **Ctrl+K** (**⌘K** on Mac) outside an input. The unfiltered picker groups campaign, Knowledge, settings and account actions. It reuses the available destinations from the header and account menu. Filter by translated or English title. Search for either Journal or Knowledge to find the journal. Transfer is available only outside the demo. Enter opens the first result for a nonempty search and Escape keeps the current page and filters. This search is local and does not query campaign content. The palette is unavailable while editing Preferences or using a dialog.

The keyboard **Skip to content** button moves past repeated campaign navigation in the browser and GPUI reading view. It stays hidden during sign-in and modal dialogs. Check it with `node tests/studio/session-actions.mjs` after the hybrid build. Check reduced motion with the browser preference enabled.

## Render plugin account pages

Run `cargo run --locked -p quill_gallery -- --plugins` for a synthetic native account. Compare monthly and annual offers with the local disclosure. The browser handoff is inert in this preview. To capture the three gallery variants on macOS, run `PWQ_GALLERY_SNAPSHOTS="$(mktemp -d)" cargo run --locked -p quill_gallery --features screenshots -- --check --plugins`.

A signed-in account can open a plugin under **Preferences → General** in the hybrid browser, **Preferences** on desktop, or **Settings → PWQ Server** on Android. The classic fallback, local demo, offline library and read-only iOS simulator do not include a plugin editor.

The server exposes enabled account pages with the account settings snapshot. `quill_design::plugins::account_pages` projects those plain JSON descriptions into a bounded set of known components. Only the server runs plugin business logic such as a WASI transform. Native hosts never install downloaded code, start a WASI engine, load a web view or interpret plugin HTML.

| Host | Display and input |
| --- | --- |
| Desktop | `quill_ui::Controls` draws GPUI rows, toggles and selects. The desktop text field handles editing and focus. |
| Android | The same GPUI controls use touch targets. Text editing opens the native keyboard. Replies belong to the current editor and are discarded after leaving it. |
| Hybrid browser | `quill_portal` produces labelled controls for the existing Preferences renderer. The host uses normal keyboard and pointer input. |

A plugin can publish information and forms with toggles, fixed choices and single-line text. For [scoped dashboards](../server/plugins.md#declare-a-dashboard), `quill_design/src/plugins/schema.rs` validates each component, source, format and action together. `account_plan` resolves the current authorised slot. Both hosts use `Page::project_usage` and `Offer::read`. Leave action dispatch, local selection and current grants with the host. Native checkout opens the server's account page. The browser rechecks the live offer before handing off to the provider. A plugin can compose these controls without a client update. A new control kind requires a new shared Rust variant, server validation, host renderers and parity tests. Older clients skip pages with unsupported controls and keep other pages usable.

**Save** posts only the declared values, plugin version and page revision to the current server. Never collect credentials in plugin fields. If saving fails, reload the account settings before editing again. The server checks the active installation, user and revision. Plugin changes do not save the rest of an open Preferences draft.

On macOS run `PWQ_CAPTURE_DEVICE_PLUGINS=1 bash tests/studio/desktop.sh dist/device-plugins` to capture the local library, workspace and modal in a new directory. Test a server page in each presentation with `node tests/studio/plugins.mjs --firefox --capture` and `PWQ_PORTAL_DIR=dist/portal node tests/studio/plugins.mjs --slots-only --firefox`. Include the navbar, Knowledge and avatar menu. Use the [plugin library](../guide/plugin-library.md) to exercise a signed-out local installation, edit, relaunch, disable and removal on both native hosts. After the strict documentation build run `python3 plugins/site/build.py` and `node tests/studio/plugin-library.mjs --firefox` to review the responsive public catalogue.

Run `node tests/studio/plugins.mjs --firefox --capture` with a rebuilt hybrid portal and server. The disposable database uses the reading and compass examples. Check the workspace and campaign cards down to 320 pixels, including navigation into Notebook. Run `node tests/studio/billing.mjs --firefox --capture` to exercise the same plan fixture used for native captures, replace it with a single meter, then withdraw it while Preferences stays open. Run `node tests/studio/billing-host.mjs` separately to check redirect isolation. Check the 1200 and 390 pixel Chromium captures and Firefox capture in `dist/review/`. Firefox opens a new session to verify the previous save. Exercise the desktop renderer's draft test with `cargo test -p power-word-quill native_forms_are_independent`, the mobile keyboard lifecycle with `cargo test --manifest-path crates/quill_mobile/Cargo.toml plugin_keyboard_reply` and the TLS client fixture with `cargo test -p quill_sync --features server-client account_preferences`.

## Check navigation and handoffs

The shared registry in `crates/quill_design/src/navigation/pages.rs` defines each page’s label, glyph, host support, access requirement and route. The Knowledge parent can resume a child. It has no independent history entry. The server has a separate allowlist so unknown URLs cannot silently open the application. Test under a prefix as well as at the root.

Run `node tests/studio/link-review.mjs` against the rebuilt hybrid bundle and disposable server. It visits the owner, editor and player pages at 1360 and 390 CSS pixels and examines account, campaign and phone menus separately. See `dist/review/link-review.json` for owner comparisons and `dist/review/navigation-grants.json` for the other roles and menus. Add new fixed labels to the inventory and verify the resulting action. Shared paths need a visible reason such as restoring a session, choosing a scope or opening the saved library directly.

Run `node tests/studio/transfer-browser.mjs --firefox` for promotion, `node tests/studio/campaign-transfers.mjs --firefox` for the signed-out transfer inbox and `node tests/studio/workspace-transfers.mjs --firefox` for workspace ownership. Browser handoffs use the configured server prefix. Confirm that access changes clear stale selections and browser history contains no record IDs.

## 1. Audit the existing surfaces

| Surface | Current renderer and responsibility | Candidate for sharing |
| --- | --- | --- |
| Desktop | GPUI, Kit Base root and text fields, window-level picker, virtual transcript | Palette, icons, controls and Knowledge presentation |
| Browser editor | GPUI WebAssembly transcript with DOM file, search, audio and editing controls | GPUI views where text input and focus work, browser file and media integration in the host |
| Server | Hybrid by default in the image. Use `?classic=1` for recovery. The hybrid uses HTML cards and SVG edges in a single Rust runtime. The full GPUI build uses a canvas throughout the workspace. | The server and tour share Rust application models and controls. |
| Android | GPUI Mobile, separate Cargo workspace and Android platform services | Portable tokens and controls, adapted touch targets and navigation |

The desktop Original Gold dark surface uses paper `#281925`, D20 `#ffd66b` and text `#fff4dc`. The server originally used `#231721`, `#ffda76` and `#fff5df` for similar roles. Set colours through semantic roles. Keep headings distinct from compact action labels, reserve filled accent buttons for primary actions and show selection with shape or weight as well as colour. Keep icon slots replaceable, with a stable accessible action name regardless of the chosen artwork. Avoid replacing infrequent or ambiguous actions with unlabelled icons.

### Cross-platform controls

The desktop recording group combines timer, pause or resume and stop behind one border. The browser has no desktop capture group. Both align the workspace tabs after a campaign divider. Signed-out accounts use a question mark and a sign-in action. Use the complete D20 glyph for transcript rolls and reserve the interrupted outline for the quill logo.

| Control | Desktop | Hybrid and full portal | Android |
| --- | --- | --- | --- |
| Sticky notes | Five columns, two rows | Same positions, keyboard navigation and reset | Same positions, long press for colours |
| Find | Keyword and value suggestions | Type `?` for available filters, scoped to accessible data | Full advanced Find and saved searches remain desktop/browser work to port |
| Attribution | Inline speaker and actor menus, cascade and revision history | Editor and cascade, no equivalent pair of inline menus | Touch editor with fewer revision controls |
| Audio | Waveform editing, split, merge and review | Playback and review without the full waveform editor | Playback where available |
| Confidence | Per-word alternatives and confidence marks | Confidence display without the desktop word picker | No equivalent word picker |

Reuse the [account preference model](../server/signin.md#appearance-and-preferences) for display choices. Both browser builds project the same Rust Preferences form into HTML. The GPUI canvas stays mounted and inert until the user leaves the form. Keep colour resolution in Rust and use browser inputs for colour selection. After rebuilding the server and both renderers, run `node tests/studio/preferences-controls.mjs`, `node tests/studio/preferences.mjs --capture` and `node tests/studio/signin.mjs --capture`. These check keyboard and pointer input, tab focus, draft cancellation, paired colours, shortcut labels, account persistence and demo isolation. The sign-in fixture discovers configured providers from a disposable server and never authenticates with an external provider. Screenshots appear under `dist/review/`.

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

Use `quill_design::tools::Tool` for shared Knowledge, session plan and playback actions. Pass the current player expansion, card density, column focus or empty-column visibility so both hosts name the next action. Keep the first session creation button labelled in an empty view. In a populated session plan, use the shared template, calendar and edit glyphs where the action is available. Use `named_tool` for compact controls and `tool_command` for primary portal buttons with a visible label. Toggle each state under **Actions** in the gallery to inspect both labels and icons.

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

Use the Rust WebAssembly target and matching wasm-bindgen CLI from the [browser guide](browser.md). For the optimised builds, put Binaryen 133's `wasm-opt` on PATH to match CI. Ubuntu 24.04 ships version 108, which produces a module that passes validation but fails when the browser initialises the sign-in page. Run the commands from the repository root.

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

The portal starts with a native browser form and renders the signed-in workspace and disposable tour on a GPUI canvas. The packaged server sets `PWQ_PORTAL_DIR` to `/usr/share/pwq/hybrid`. A standalone binary with the variable unset serves the embedded classic client. For a local comparison, use a fresh development database and synthetic content.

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

- Both signed-in web hosts use the same compact navigation at 700 CSS pixels and below. The menu takes over workspace actions and the campaign picker moves into the header. The demo uses a separate full-width campaign title above its three tabs on phones. Keep the colour control immediately before the avatar. Resize an open campaign across this boundary and verify the menu, workspace actions and mounted runtime with `node tests/studio/portal.mjs --postgres`.
- Rust in `quill_studio/src/portal` handles layout, navigation controls, dialogs, editing, cards, boards, timelines and graph presentation. It uses the shared palette, glyphs, controls and graph layout alongside Kit input and slider state.
- `quill_portal` owns navigation, forms and actions for sign-in, invitations, workspace access, notebooks, libraries, transfers, session review and jobs. It has no GPUI dependency. The tour uses the same actions against a synthetic Rust data source. The browser commits a tour edit to tab storage before Rust reports success.
- GPUI receives Rust presentation values directly. The browser accessibility tree and visible reading view come from these same values. JavaScript does not project an independent application into GPUI. Each action handle belongs to a rendered control. Switching pages or closing a form retires its handles. The model checks the workspace and request context before accepting a response. Server permissions remain authoritative.
- Use `command`, `caption`, `sheet` and `labelled` for fixed messages from the server language catalogues. Use `button`, `text`, `dialog` and `label` for dynamic names and document content. Use `App::message` and `App::message_with` for fixed labels that accompany dynamic values. The browser and desktop both use `quill_design::messages::interpolate` to insert values once. The catalogue generator checks explicit literal message requests in every language. Keep dynamic menu labels on the fixed list and keep submitted option values unchanged. Missing translations use English.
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

A reload starts a new runtime. External identity providers, the separate single-session editor, sign-out and the demo expiry boundary can still navigate away or reload. The shell restores [named pages](../server/signin.md#appearance-and-preferences) after sign-in. A per-tab selection hint is checked against the fresh workspace list and session catalogue. Keep the server route allowlist aligned with the Rust destinations. Never include document IDs, grants or drafts in the URL.

### Verify changes

Run these from the repository root after both builds. The PostgreSQL test requires PostgreSQL tools on PATH and an unprivileged Unix account. It creates a private cluster on a temporary Unix socket and checks persistence across two fresh Chrome profiles. Omit `--postgres` for demo-only coverage.

```sh
cargo test --locked -p quill_portal
node tests/studio/notebook-host.mjs --firefox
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

Run `node tests/studio/session-playback.mjs` with PostgreSQL tools and Chrome available. It seeds a disposable account with muted synthetic audio. Check focus on the player disclosure, both sliders during playback and pointer drags, and start and end brackets before and after changing layouts. On a phone, swipe the 30-second waveform window without seeking, then tap to seek. Compare the expanded and compact captures at desktop and phone widths.

Run `node tests/studio/campaign-picker.mjs --firefox` to check the library hierarchy, workspace isolation and direct session selection. Run `node tests/studio/session-scroll.mjs --firefox` to check that the phone transcript renders at most 64 entries, keeps its reading position in both directions and retains explicit page controls on wider windows. Append `--long` to scroll through 2,564 synthetic entries in both directions.

### Verify session preparation

Use the synthetic desktop captures for **Knowledge → Prepare** as the reference for the hybrid portal. Build the hybrid portal and set `PWQ_SERVER` to a disposable local server binary and `PWQ_PORTAL_DIR` to the absolute path of `dist/hybrid`. Run `node tests/studio/prepare.mjs` to create a plan, check attendance and open a recap from selected evidence in Chrome and Firefox. Compare the captures in `dist/preparation` at desktop width and at 390 CSS pixels. The campaign search and the draft action must stay reachable on the smaller screen. Check direct navigation to `/prepare` under both the root and the configured base path.

For notification checks, use only the temporary loopback receiver in `tests/server/extensions.py`. Never use an actual Discord channel. The demo has no outbound destinations.

### Compare browser screens

On a configured server, the [hybrid sign-in page](../images/hybrid-signin.png) shows the available login methods. In the demo, open **Sessions** to compare the transcript with the [desktop view](../images/transcript.png). Check the speaker grouping, Foundry rolls and classification tabs.

[![The hybrid Sessions view with The Silent Beacon, a highlighted passage and public rolls](../images/hybrid-sessions.png)](../images/hybrid-sessions.png)

Choose the avatar and **Preferences** to check the account controls. Compare the [light and dark previews](../images/hybrid-theme.png) under **Theme**. Text zoom stays local to the device.

[![General preferences for language, sharing, submit key, colour vision and text zoom in the hybrid portal](../images/hybrid-preferences.png)](../images/hybrid-preferences.png)

### Keep the two renderers aligned

The hybrid shell runs the Rust controller and presents its authorised controls as native HTML. Sign-in, workspace management, Sessions, Notebook, Journal, Board, Graph and Timeline work without a GPUI runtime. Both builds share Rust definitions for actions, field kinds, graph layout, Knowledge cards, theme values and icon choices. The host handles browser I/O. Keep grants, server responses and storage decisions out of the skin. Change colours and dimensions in `quill_design` and regenerate the CSS through the build script. Add shared icons to the Rust catalogue.

### Use the shared Graph

In the hybrid build, open **Knowledge → Graph** to see native HTML cards joined by SVG paths. The desktop and browser use the same Rust code for card bounds, typography, connector routes, arrowheads and stroke patterns. The browser recomputes the paths on resize. Labels stay in the original authorised buttons. The SVG contains only drawing instructions and is hidden from screen readers.

[![Hybrid Graph with the Hollow Beacon, directional links and a source inspector](../images/hybrid-graph.png)](../images/hybrid-graph.png)

- Select a neighbour to centre it. **Back** and **Forward** follow the selection history. **Find path** shows the route to another linked entry.
- Use **Layers** to change layer depth and zoom. Drag empty space to pan, or use the arrow keys with a card focused. **Home** centres the hub. Touch and trackpad scrolling work on oversized diagrams.
- Under 560 pixels of available graph width, or if drawing fails, browse the same buttons in a grid. Opening another page releases the SVG and disconnects its resize observer.

The hybrid shell loads the two small Graph host scripts on demand. The shell's Rust instance handles projection. Opening Graph downloads no additional WASM. The old `?graph=gpui` switch has no effect. The separate full GPUI portal remains available for comparisons. The server negotiates Brotli and uses immutable asset URLs while account data stays out of the static cache. Rebuild the server and hybrid assets together before restarting a local preview.

### Change Graph once

Start with the shared Rust model. For example, change a zoom limit in `quill_design/src/graph/controls.rs`, update the expected limits in the shared fixture and browser sequence, and rebuild both hosts. A new visual control may need a GPUI widget and an HTML equivalent. Give it one Rust action and a common accessible name.

| Decision | Owner |
| --- | --- |
| Two hops, Layers, direction, steps, bounds, active and disabled states | `GraphView`, `GraphInspector` and `GraphAction` in `quill_design` |
| Back and Forward, including the 32-step limit and discarding invalid targets | `GraphHistory` with an identity check from the host |
| Card glyph, source badge, read or follow action and inspector excerpt | `GraphCard` and `EntryHeading` |
| Layer ranking, directional arrows, card and connector geometry, keyboard pan and centring | `quill_design::graph` |
| Permitted records, relationship metadata, native scrolling, focus, storage and effects | Desktop or browser host |

Desktop supports private relationships and manual layouts. Both portal renderers use the same relationship filters when a server-authorised private entry supplies a relationship type for an explicit visible link. Shared links remain generic. Scope the filter to cards, layers and pathfinding, and clear it when no typed links remain. Desktop saves bookmarks in the campaign book. Browser bookmarks last for the visit. Both hosts resolve a history entry against the current authorised records.

The desktop and portal adapters replay `crates/quill_design/tests/fixtures/graph_controls.rs`. The linked entries deliberately arrive in a different order from their titles. A directional ring skips arrows between siblings even when the source comes first in display order. Layers restores the complete set of visible edges. The browser test also drives the controls through the two browser renderers and checks names, states, limits and navigation after every step.

Build both variants, start with clean browser profiles and use the same browser tools as the portal tests above. PostgreSQL tools must be on PATH for the persistence check.

```sh
cargo test --locked -p power-word-quill --bin power-word-quill graph_controls_parity
cargo test --locked -p quill_portal --lib graph_controls_parity
cargo test --locked -p quill_design -p quill_portal -p quill_studio --no-default-features --features hybrid --lib
node --test tests/studio/portal-pixels.test.mjs
node tests/studio/hybrid-workflows.mjs --postgres
node tests/studio/hybrid-graph.mjs
node tests/studio/knowledge-events.mjs
node tests/studio/portal-parity.mjs
node tests/studio/hybrid-perf.mjs 5
node tests/studio/hybrid-perf.mjs 3 --idle --clients=hybrid
```

The Portal visual and behavioural parity workflow checks the dependency boundary and the order, names, states and glyphs of controls in the two browser builds. For Sessions, Journal, Board, Graph and Timeline it also compares the hybrid workspace with an approved native Mac reference in both Chrome and Firefox. Notebook uses the full GPUI browser as its visual reference. Both captures must also show a continuous index beside the note. If a blank strip cuts through the index and the source link, inspect the fixed navigation overlay and the canvas before changing the comparison thresholds. When fresh Mac captures are supplied, Notebook and Prepare also have independent native regression checks. The scheduled session test in `tests/studio/prepare.mjs` checks browser controls at six widths. Text shaping and line wrapping can differ.

### Review the five workspaces

Use **Sessions** to switch transcripts within the current campaign. The search box runs the desktop Find parser locally over the selected transcript. Try `speaker:Robin tag:(ic narration)`, `has:highlight colour:1` or `chapter:"The last ferry"` in the demo. Some filters require extra metadata. For example, the portal reports that it lacks the roster when asked for `speaker:@gm`. Campaign-wide server search retains its own supported fields. **Review** lists unresolved flags, unidentified speakers, unclassified speech and in-character lines with missing actors. A classification change in a shared session opens a review before saving. The unfiltered demo applies the change immediately. Use the pencil for a single line.

**Session tools** opens References, Highlights, Actors and Curate beside the transcript. Use them to find mentions, revisit highlighted passages, filter by actor or jump to a chapter. The panel operates on shared session data. Local recording, microphone setup for desktop capture, the local reference library and vault publication remain separate.

| Knowledge view | Shared presentation | Browser behaviour |
| --- | --- | --- |
| Journal | Collection order, icons, current selection, links and column widths | Read an illustrated entry, follow linked titles and inspect discussion or sources. |
| Board | Collection and status grouping, priority and lane rules | Focus one column, switch card density and hide empty columns. |
| Graph | Node cards, directed edges, placement and bounded path search | Open neighbours or layers, find a route and return to a prior selection. Browser views last for this visit. |
| Timeline | Date validation, ordering, overlapping intervals and page size | Switch between story and recording time, narrow the range or select a month and day. A recording time without a date stays undated. |

The browser uses only the entries authorised for that account. Controls for local archives, manual graph arrangement, private relationship editing or external transfers can differ. Neither the shared layout nor a hidden control grants permission.

### Compare with a fresh Mac render

Run the following on macOS with the two browser builds and test server binary ready. Use a fresh output directory. The capture command builds a separate hidden-window configuration of the real desktop and loads the bundled Lantern Coast fixture in a temporary directory. It needs a graphical login and a working Metal device.

```sh
export PWQ_DESKTOP_CAPTURES=dist/desktop-parity
bash tests/studio/desktop.sh "$PWQ_DESKTOP_CAPTURES"
node tests/studio/portal-parity.mjs
node tests/studio/workspace-report.mjs
node tests/studio/hybrid-graph.mjs
node tests/studio/workspace-report.mjs --graph
```

The hidden Mac host also checks the four session tools, Review Queue, keyboard shortcuts, Licenses, the seven Settings tabs, Notebook and Transfer. The Settings preview uses temporary demo preferences and skips host device discovery. These captures show synthetic data, including empty states.

Open `dist/portal-parity/workspaces.html` locally. Choose **Notebook** to compare the native page, both browser engines and the full GPUI browser build. The additional `--graph` report opens at Graph and includes GPUI versus SVG and Chrome versus Firefox comparisons in `dist/portal-parity/graph.html`. The report embeds the synthetic PNGs. Click an image to enlarge it or use the arrow keys to change views. To include earlier browser captures, set `PWQ_PREVIOUS_CAPTURES` to a separate directory with matching hybrid PNG filenames.

The checked-in `tests/studio/desktop-reference.json` contains colour and ink counts for a 10 × 10 grid over the first 1360 × 684 logical pixels below the app navigation. CI uses this small reference without a Mac GPU. Setting `PWQ_DESKTOP_CAPTURES` also checks the freshly rendered desktop against it. Review the actual images for missing content, clipping and unexpected layout changes. Only after accepting a new desktop design, run `node tests/studio/portal-parity.mjs --record` with that variable set, inspect the updated reference and rerun without the flag. Keep screenshots under `dist/`.

### Compare cold and cached visits

The following medians come from five rotating rounds per build on Apple Silicon macOS 27.3, using Chrome 159 and Firefox 153.8 on loopback. Each fresh profile opened the same synthetic Transcript automatically. The second visit reused its cache after opening Graph, switching to Board and returning to Graph. The benchmark waits for the view's readiness signal and two animation frames. This measures a usable demo screen with no manual login time. The first byte column starts at the initial HTML response to isolate rendering from variable profile startup delays in Firefox.

| Browser | Build | Cold (ms) | From first byte (ms) | Cached (ms) | Initial (MiB) | Graph open (MiB) | Cached initial (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Firefox | Classic | 1373 | 86 | 40 | 986 | 1025 | 1037 |
| Firefox | Full GPUI | 1663 | 342 | 290 | 1323 | 1417 | 1511 |
| Firefox | Hybrid SVG | 1343 | 99 | 43 | 1009 | 1070 | 1087 |
| Chrome | Classic | 49 | 47 | 48 | 482 | 489 | 501 |
| Chrome | Full GPUI | 339 | 338 | 150 | 557 | 575 | 586 |
| Chrome | Hybrid SVG | 90 | 87 | 48 | 494 | 544 | 561 |

### Graph navigation and memory

Graph timings start at the navigation click and include two animation frames. The SVG test waits for the shared paths and positioned controls. The classic and full GPUI tests detect their Graph controls. Revisit means moving to Board and back in the same document.

| Browser | Build | First Graph (ms) | Revisit (ms) | Initial WASM (bytes) | Extra Graph WASM (bytes) |
| --- | --- | ---: | ---: | ---: | ---: |
| Firefox | Classic | 12 | 23 | 0 | 0 |
| Firefox | Full GPUI | 13 | 11 | 4003864 | 0 |
| Firefox | Hybrid SVG | 33 | 28 | 435348 | 0 |
| Chrome | Classic | 33 | 42 | 0 | 0 |
| Chrome | Full GPUI | 15 | 24 | 4003864 | 0 |
| Chrome | Hybrid SVG | 51 | 47 | 435348 | 0 |

The hybrid and full GPUI builds transferred zero WASM bytes on cached visits. The SVG renderer uses the shell’s Rust instance and loads two small JavaScript modules on demand. The earlier experimental hybrid GPU renderer at `3d88f4c3` downloaded another 2,572,399 WASM bytes when opening Graph. In that earlier run, Graph took 223 ms in Firefox and 130 ms in Chrome, with whole-browser footprints of 1,390 MiB and 608 MiB respectively. The earlier SVG implementation took 35 ms and 53 ms, with footprints of 1,069 MiB and 545 MiB.

The separate retention run used three fresh profiles per browser for the hybrid build. Each profile opened Board, switched to Graph and back three times, and waited about ten seconds after the first return without forcing garbage collection. All numbers below are MiB. Deltas are the medians of differences within each profile, so they can differ from a subtraction of column medians. Negative values reflect browser memory reclamation and sampling variability.

| Browser | Build | Board | Graph | Open Δ | First return | After 10 s | Idle Δ | Third return |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Firefox | Hybrid SVG | 1070 | 1071 | 6 | 1041 | 948 | -122 | 1017 |
| Chrome | Hybrid SVG | 540 | 555 | 15 | 470 | 429 | -109 | 462 |

Memory covers the physical footprint of the entire isolated browser process tree, including browser services. These are local measurements of the synthetic campaign in headless browsers. They do not isolate GPU allocations or establish a leak. Results can vary with the graphics backend and device. Raw samples are in `dist/hybrid-perf/` and `dist/hybrid-perf/idle/`.

## Campaign tabletop checks

Use the [coverage matrix](../foundry/coverage.md) to separate document permissions, tabletop capabilities and supported rulesets. Keep access counts local to the paired Foundry user. Treat library cursors as single-use handles on the active connection. On revocation or invalidation, discard the selection, body and cursor together. Never interpret a single paged read as a complete book. The optional Owlbear preview accepts only reviewed labels and has no authority to publish or reach a relay.

The current campaign owner is the PWQ GM. Check wizard access with that account’s existing login. Offer a campaign transfer while the wizard is open. Verify that both parties lose design access during staging and that only the recipient can reopen the wizard after acceptance. Check the connected Foundry GM independently. Test a lost Foundry connection and source changes in **Configure Compendiums**. Verify that opening the paired catalogue needs no extra code and has no fixed time window. Keep publication, evidence and transfer checks tied to PWQ ownership. Require approval from the active Foundry GM for creation in the world. Leave evidence pins and the relay target behind when copying. Run `node tests/studio/link-review.mjs` against the hybrid build to compare same-destination actions at wide and narrow widths.

Keep the native operation allowlist in `quill_sync::WizardSession::permits`. Exercise provider sign-in with a disposable issuer. Test both the normal and design-only exchanges, cancellation, a mismatched account and replay. On Android, verify that a suspended callback cannot redeem itself and that an abandoned proof expires without a UI tick. Compare the encounter editor and balance preview in the native captures with the hybrid workflow. Selecting an alternative must only edit the unsaved form.

Use an isolated server binary, a disposable PostgreSQL cluster and a rebuilt hybrid bundle. Run the following from the repository root. The browser library test uses a simulated relay. Pass a screenshot directory before `--firefox` for Chromium captures, or omit it when measuring memory. The full clock test creates a temporary 461 MB recording and checks public rolls against the running room and audio ranges.

```sh
node tests/studio/vtt-workflow.mjs
PWQ_TEST_PREFIX=/games/pwq node tests/studio/vtt-workflow.mjs --firefox
# Optional coverage against the locally generated v14 index
PWQ_PF2E_CACHE=/absolute/path/to/pf2e.json cargo test --locked --manifest-path crates/quill_server/Cargo.toml all_indexed_monsters -- --ignored --nocapture
node tests/studio/vtt-library.mjs --firefox
node tests/studio/relay-host.mjs
node tests/studio/wizard-host.mjs
python3 tests/server/foundry_relay.py
python3 tests/server/signin.py
python3 tests/server/wizard.py
python3 tests/server/wizard_mcp.py
python3 tests/server/roll_clock.py --full-audio
python3 tests/server/upgrade.py
```

### Campaign navigation on smaller screens

Keep the main destinations in order when a drawer selection adds its own tab. Audio occupies the Sessions position for listeners without transcript access. Keep Notebook creation actions on their own row on phones. On tablets, adjacent destinations can use their glyphs with translated tooltips and accessible names.

With keyboard focus on a campaign or Knowledge destination, use Left and Right to move between available destinations or Home and End to reach the first and last. Press Enter or Space to activate. Arrow navigation alone must leave the current document, route and playback unchanged. Check both hosts with `tests/studio/portal-navigation.mjs` and `tests/studio/layout-review.mjs`.

### Review responsive changes

Run `node tests/studio/layout-review.mjs --matrix` with the hybrid bundle and the matching server. The fixture uses synthetic dialogue and silent audio. It checks horizontal overflow, overlapping toolbar buttons, clipped controls and unnamed buttons across 320, 360, 390, 768, 1024, 1360 and 1920 pixel widths. Review the PNGs in `dist/review/layout` as well. The automated checks cannot catch a duplicated action or an uneven heading inset.

Run `PWQ_PORTAL_DIR=dist/hybrid node tests/studio/prepare.mjs` to check creating a plan, reusing it, viewing statistics and drafting a recap. Run `node tests/studio/session-playback.mjs` for clip selection, `node tests/studio/track-resume.mjs` for interrupted uploads and `node tests/studio/compact-review.mjs --locales` for compact translated layouts. Keep permission changes and empty states in the fixtures.

## Session workflow scorecard

Use synthetic accounts and disposable sessions. Run `cargo test --locked -p quill_design -p quill_portal` for the portable checks and build the hybrid bundle before exercising the browser.

| Workflow | Passing condition | Regression check |
| --- | --- | --- |
| Opening a recording | Cancel or replace a pending upload. A late grant must remain silent. | `cancelling_or_replacing_a_pending_take_drops_late_grants` and `node tests/studio/play-interruption.mjs` |
| Listening | Verify transport, waveform and track choice at 390 and 1440 pixels. | `node tests/studio/session-playback.mjs` |
| Android streaming | On the synthetic emulator, keep pause available during buffering. Switching tracks clears stale feedback. | `bash tests/android/accessibility.sh SERIAL` and a manual playback stall |
| Export | Untimed dialogue stays in documents. A changed format or grant invalidates the pending result. | `export_preview_and_download_use_the_same_grant_revision_and_cues` and `node tests/studio/session-download.mjs` |
| Draft recovery | List authorised titles without reading bodies. Never publish on reconnect. | `writing_index_lists_only_authorised_drafts_without_reading_bodies` and `corrections_commit_locally_then_compare_against_new_grants_and_version` |
| Session permissions | Confirm viewer and editor restrictions at both widths and hide the tools after revocation. | `session_access_explains_effective_limits_until_revocation` |
