# Maintain this manual

The site uses [Zensical](https://zensical.org/docs/) and the navigation in `zensical.toml`. Edit Markdown under `docs/` and use relative links to other Markdown files. Use a temporary campaign with synthetic data for screenshots. Save PNGs under `docs/images/`, link the full-size capture and give it descriptive alt text. Keep the README to three screenshots or fewer.

## Capture the tour

Use Original Gold for the main walkthrough and show other palettes in the theme and accessibility examples. For the [classification screenshot](../guide/editing.md#classify-dialogue), open the classification name beside Mara’s question. Keep the pointer away from the left margin and leave the insertion preview inactive. The green divider belongs to [inserting a missed line](../guide/editing.md#insert-a-missed-line).

On macOS run `bash tests/studio/desktop.sh dist/desktop`, `PWQ_CAPTURE_TOUR=1 bash tests/studio/desktop.sh dist/details` and `PWQ_CAPTURE_DEVICE_PLUGINS=1 bash tests/studio/desktop.sh dist/devices` separately. Each destination must be new. The hidden window uses a disposable fixture. Inspect menu position and clipping before accepting the images.

Capture the default demo from the packaged server or [run the hybrid portal](shared-ui.md#run-the-hybrid-portal) locally. Use `/demo?classic=1` for classic screenshots and label those separately.

### Recreate the examples

The [tour](../gallery.md) follows the Lantern Coast. Use **The Silent Beacon** for dialogue, **The Hollow Beacon** for Knowledge and **Harbour records** for a standard multi-page journal. Keep timestamps, spelling and captions consistent within each example. The desktop demo banner identifies an isolated fixture. The Wizard and account captures demonstrate capabilities that require an authorised campaign or account outside the public demo.

- **Desktop** uses the three capture runs above. In `scripts/tour.csv`, `desktop.sh:tour` selects the detail run and `desktop.sh:plugins` selects the device plugin run.
- **Browser** needs [the hybrid portal and synthetic PostgreSQL tests](shared-ui.md#run-the-hybrid-portal). Set `PWQ_PORTAL_DIR=dist/hybrid` and point `PWQ_SERVER` at the local test server executable. Run the commands below separately. Use the recorded source filename under `dist/` to locate the correct state and width.
- **Android** uses a disposable [QuillSynthetic emulator](android.md). Follow the [three-entry walkthrough](../guide/phone.md#try-a-three-entry-journal) from an empty app. Capture only that emulator with `adb -s SERIAL exec-out screencap -p > dist/android/journal.png` after creating the destination directory. Reject any capture showing a personal notification, account or pairing code.
- **Operator** uses its own synthetic dashboard. Never capture a production console or a real purchase.

```sh
node tests/studio/layout-review.mjs
node tests/studio/signin.mjs --capture
node tests/studio/billing.mjs --capture
node tests/studio/session-playback.mjs
node tests/studio/vtt-library.mjs dist/foundry
PWQ_CONSOLE_CAPTURE=dist/operator python3 tests/server/dashboard.py --browser
```

### Register a reviewed image

Inspect the full-size PNG, use the release actually captured and check the caption against the visible selection. Recording replaces the named image in `docs/images/` and updates its row in `scripts/tour.csv`. The version below is the baseline for this tour. Use the corresponding source version for a later refresh.

```sh
.venv-docs/bin/python scripts/tour.py record --version 0.7.2 --platform hybrid --fixture vtt-library.mjs foundry-browser=foundry/browser-journal-contents.png
.venv-docs/bin/python scripts/tour.py check
```

Keep the two journal captures aligned with the [connector guide](https://github.com/vechs/power-word-quill-connector/blob/main/docs/journals.md). The screenshot review workflow flags pull requests touching UI sources without corresponding platform captures. If the appearance did not change, explain what you checked in the pull request. An inventory match verifies file integrity only. Check the actual screen for changed behaviour.

## Update credits

Edit `crates/quill/assets/acknowledgements.json` and translate any new role in each desktop catalogue. Check each licence against its upstream source. Only reuse the MIT or Apache template if its terms match. Run `python3 scripts/package-rust-licenses.py --docs` and commit the generated `docs/reference/acknowledgements.md` and `crates/quill_server/web/licenses.json`. Browser builds add the selected renderer’s Cargo inventory to the built-in credits. The classic demo includes the built-in notices in its script to preserve its no-network policy. CI checks this page against the desktop credits before publishing.

## Preview locally

Run from the repository root with Python 3.12. On Windows, replace the virtual environment’s `bin` directory with `Scripts`.

```sh
python3 -m venv .venv-docs
.venv-docs/bin/python -m pip install -r requirements-docs.txt
.venv-docs/bin/python scripts/package-rust-licenses.py --check-docs
.venv-docs/bin/zensical build --clean --strict
.venv-docs/bin/python plugins/site/build.py
.venv-docs/bin/python scripts/tour.py prepare
node tests/studio/docs-tour.mjs
node tests/studio/docs-tour.mjs --firefox
```

The prepare step generates responsive WebP previews inside `site/`, keeps the linked full-size PNGs and checks local links, fragments and image candidates. The browser tests use an ephemeral loopback server with the Pages prefix and save captures to `dist/docs-tour/`. Use Chrome and Firefox with geckodriver on the path. For interactive Markdown editing run `.venv-docs/bin/zensical serve` and open the printed address. Repeat the clean build and prepare step to inspect the final images. Check sidebar navigation, local links and image readability at desktop and phone widths. Keep the [relay examples](../foundry/relay.md) aligned with the companion repository. Never include a real configuration under the published directory.

## Publish on GitHub Pages

In the desktop repository, choose **Settings → Pages → Build and deployment → Source → GitHub Actions**. Ensure the `github-pages` environment permits deployments from `main`. The [documentation workflow](https://github.com/vechs/power-word-quill/blob/main/.github/workflows/docs.yml) checks relevant pull requests and publishes on relevant pushes to main. To redeploy, use **Actions → Documentation → Run workflow** on main.

The output is `site/`. Only the deployment job receives Pages and identity-token permissions. It uses GitHub’s Pages environment and publishes independently of the desktop release tags. See [GitHub’s workflow guide](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages) and [Zensical’s publishing guide](https://zensical.org/docs/publish-your-site/).
