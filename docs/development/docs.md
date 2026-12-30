# Maintain this manual

The site uses [Zensical](https://zensical.org/docs/) and the navigation in `zensical.toml`. Edit Markdown under `docs/` and use relative links to other Markdown files. Use a temporary campaign with synthetic data for screenshots. Save PNGs under `docs/images/`, link the full-size capture and give it descriptive alt text. Keep the README to three screenshots or fewer.

## Capture the tour

Use Original Gold for the main walkthrough and show other palettes in the theme and accessibility examples. For the [classification screenshot](../guide/editing.md#classify-dialogue), open the classification name beside Mara’s question. Keep the pointer away from the left margin and leave the insertion preview inactive. The green divider belongs to [inserting a missed line](../guide/editing.md#insert-a-missed-line).

Capture the default demo from the packaged server or [run the hybrid portal](shared-ui.md#run-the-hybrid-portal) locally. Use `/demo?classic=1` for classic screenshots and label those separately.

## Update credits

Edit `crates/quill/assets/acknowledgements.json` and translate any new role in each desktop catalogue. Check each licence against its upstream source. Only reuse the MIT or Apache template if its terms match. Run `python3 scripts/package-rust-licenses.py --docs` and commit the generated `docs/reference/acknowledgements.md` and `crates/quill_server/web/licenses.json`. Browser builds add the selected renderer’s Cargo inventory to the built-in credits. The classic demo includes the built-in notices in its script to preserve its no-network policy. CI checks this page against the desktop credits before publishing.

## Preview locally

Run from the repository root with Python 3.12. On Windows, replace the virtual environment’s `bin` directory with `Scripts`.

```sh
python3 -m venv .venv-docs
.venv-docs/bin/python -m pip install -r requirements-docs.txt
.venv-docs/bin/python scripts/package-rust-licenses.py --check-docs
.venv-docs/bin/zensical build --clean --strict
.venv-docs/bin/zensical serve
```

Open the address printed by the server. Check sidebar navigation, local links and image readability at desktop and phone widths. Keep the [relay examples](../foundry/relay.md) aligned with the companion repository. Never include a real configuration under the published directory.

## Publish on GitHub Pages

In the desktop repository, choose **Settings → Pages → Build and deployment → Source → GitHub Actions**. Ensure the `github-pages` environment permits deployments from `main`. The [documentation workflow](https://github.com/vechs/power-word-quill/blob/main/.github/workflows/docs.yml) checks relevant pull requests and publishes on relevant pushes to main. To redeploy, use **Actions → Documentation → Run workflow** on main.

The output is `site/`. Only the deployment job receives Pages and identity-token permissions. It uses GitHub’s Pages environment and publishes independently of the desktop release tags. See [GitHub’s workflow guide](https://docs.github.com/en/pages/getting-started-with-github-pages/using-custom-workflows-with-github-pages) and [Zensical’s publishing guide](https://zensical.org/docs/publish-your-site/).
