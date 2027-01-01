"""Collect source acknowledgements and crate notices for the requested target."""
import html
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def acknowledgements():
    templates = {
        "MIT": ((ROOT / "LICENSE.md").read_text(encoding="utf-8"), 2),
        "OFL-1.1": ((ROOT / "vendor/gpui/assets/fonts/ibm-plex-sans/license.txt").read_text(encoding="utf-8"), 0),
        "Apache-2.0": ((ROOT / "vendor/gpui/LICENSE-APACHE").read_text(encoding="utf-8"), 0),
    }
    path = ROOT / "crates/quill/assets/acknowledgements.json"
    for credit in json.loads(path.read_text(encoding="utf-8")):
        template, line = templates[credit["license"]]
        attribution = template.splitlines()[line]
        if not attribution.startswith("Copyright ") or not credit["copyright"].startswith("Copyright "):
            raise ValueError(f"Review the copyright notice for {credit['name']}")
        yield credit, template.replace(attribution, credit["copyright"], 1)


def write_credits(destination):
    destination.mkdir(exist_ok=True, parents=True)
    for credit, text in acknowledgements():
        (destination / (credit["name"] + ".txt")).write_bytes(text.encode("utf-8"))


def featured():
    return [
        {"name": "Power Word Quill", "role": "", "license": "MIT",
         "text": (ROOT / "LICENSE.md").read_text(encoding="utf-8")},
        {"name": "Game content", "role": "", "license": "Source notices",
         "text": (ROOT / "crates/quill_design/game-content.txt").read_text(encoding="utf-8")},
        *({"name": credit["name"], "role": credit["role"],
           "license": credit["license"], "text": text}
          for credit, text in acknowledgements()),
    ]


def browser(path, feature):
    # Resolve the selected renderer only. The standalone editor and desktop
    # build have different dependency inventories.
    metadata = json.loads(subprocess.check_output([
        os.environ.get("CARGO", "cargo"), "metadata", "--locked",
        "--manifest-path", str(ROOT / "crates/quill_studio/Cargo.toml"),
        "--no-default-features", "--features", feature,
        "--filter-platform", "wasm32-unknown-unknown", "--format-version", "1",
    ]))
    entries = featured()
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        collect(metadata, root, "quill_studio")
        for row in (root / "rust-packages.txt").read_text(encoding="utf-8").splitlines():
            name, license_id, _ = row.split("\t")
            folder = root / "rust" / name
            texts = [f.name + "\n\n" + f.read_text(encoding="utf-8", errors="replace")
                     for f in sorted(folder.rglob("*")) if f.is_file()]
            entries.append({"name": name, "role": "Rust dependency",
                            "license": license_id, "text": "\n\n".join(texts)})
    path.write_text(json.dumps(entries, ensure_ascii=False), encoding="utf-8")


def manual(check):
    path = ROOT / "docs/reference/acknowledgements.md"
    sections = ["""<!-- Generated with python3 scripts/package-rust-licenses.py --docs -->
# Acknowledgements

Power Word Quill is [MIT licensed](https://github.com/vechs/power-word-quill/blob/main/LICENSE.md). Thank you to the developers whose work makes local transcription, editing and review possible.

## Projects we build on

Select a project name to visit its repository. Expand the licence beneath it to read the notice offline."""]

    for credit, text in acknowledgements():
        cleaned = "\n".join(line.rstrip() for line in text.strip().splitlines())
        sections.append(f"""### [{credit['name']}]({credit['url']})

{credit['role']}

<details>
<summary>{credit['license']} · {html.escape(credit['copyright'])}</summary>
<pre style="white-space: pre-wrap; overflow-wrap: anywhere">{html.escape(cleaned)}</pre>
</details>""")

    sections.append("## Game content\n\n" + (ROOT / "crates/quill_design/game-content.txt").read_text(encoding="utf-8").strip())
    sections.append("""## Find the credits for your build

Open **[Settings](../guide/settings.md) → About**. Search by project or licence, then choose an entry to read its notice. Select it again to collapse the text. The GitHub and Documentation buttons open your browser.

In the server or demo browser, open your **avatar → Licenses**. Search by project or licence, then expand an entry to read the notice. The packaged interface includes its WebAssembly dependency list. The standalone classic interface and the classic tour include the built-in credits.

The dependency list varies by operating system and build. Each desktop package includes a `rust-packages.txt` inventory generated from Cargo and the notices supplied by dependencies. If a package omits a licence file, About shows the declared licence and links to its project when available.

| Package | Where to find the files |
| --- | --- |
| macOS | In Finder, choose **Show Package Contents** on the app, then open `Contents/Resources/Licenses`. Additional media notices are in `Contents/Resources/FFmpeg`. |
| Linux and Windows | Open `licenses` beside the executable. |
| Nix | Open `share/licenses/power-word-quill` under the package output. |

Unpackaged development builds can display the built-in credits without the packaged inventory. See the [dependency lockfile](https://github.com/vechs/power-word-quill/blob/main/Cargo.lock) for versions across the workspace.""")
    data = ("\n\n".join(sections) + "\n").encode("utf-8")
    credits = ROOT / "crates/quill_server/web/licenses.json"
    fallback = (json.dumps(featured(), ensure_ascii=False, indent=2) + "\n").encode("utf-8")
    for output, content in [(path, data), (credits, fallback)]:
        if check:
            if not output.is_file() or output.read_bytes().replace(b"\r\n", b"\n") != content:
                sys.exit("Regenerate acknowledgements with python3 scripts/package-rust-licenses.py --docs")
        else:
            output.write_bytes(content)


def package_dependencies(metadata, package_name):
    # Even with --filter-platform, Cargo resolves every workspace member.
    # Follow only the requested package's edges so the portal probe stays Linux-only.
    root, = (p["id"] for p in metadata["packages"]
                if p["id"] in metadata["workspace_members"] and p["name"] == package_name)
    nodes = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
    pending = [root]
    seen = set()
    while pending:
        package = pending.pop()
        if package not in seen:
            seen.add(package)
            pending.extend(nodes[package])
    return seen


def collect(metadata, destination, package):
    dependencies = package_dependencies(metadata, package)
    if package == "quill_mobile":
        destination.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(ROOT / "LICENSE.md", destination / "PowerWordQuill.txt")
    else:
        write_credits(destination)
    packages = []
    for crate in metadata["packages"]:
        root = Path(crate["manifest_path"]).parent
        vendored_fontdb = root == ROOT / "crates/compat/fontdb-0.24"
        if (crate["source"] is None and not vendored_fontdb) or crate["id"] not in dependencies:
            continue
        name = f'{crate["name"]}-{crate["version"]}'
        packages.append(f'{name}\t{crate["license"] or ""}\t{crate["repository"] or ""}\n')
        notices = [
            file for file in root.iterdir()
            if file.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE"))
        ]
        if crate["license_file"]:
            notices.append(root / crate["license_file"])
        if crate["name"] == "aws-lc-sys":
            notices.append(root / "aws-lc" / "LICENSE")
        for file in notices:
            if file.is_file():
                target = destination / "rust" / name / file.relative_to(root)
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(file, target)
    (destination / "rust-packages.txt").write_text("".join(sorted(packages)), encoding="utf-8")


if __name__ == "__main__":
    if sys.argv[1] in ("--docs", "--check-docs"):
        manual(check=sys.argv[1] == "--check-docs")
        sys.exit(0)
    if sys.argv[1] in ("--hybrid", "--portal"):
        browser(Path(sys.argv[2]), sys.argv[1][2:])
        sys.exit(0)
    if sys.argv[1] == "--notices":
        write_credits(Path(sys.argv[2]))
        sys.exit(0)
    # Read bytes directly to avoid legacy Windows PowerShell pipeline encoding.
    web = sys.argv[2] == "wasm32-unknown-unknown"
    android = sys.argv[2] == "aarch64-linux-android"
    features = [] if web or android else ["--features", "power-word-quill/live-whisper"]
    if android:
        features = ["--manifest-path", str(ROOT / "crates/quill_mobile/Cargo.toml")]
    metadata = json.loads(subprocess.check_output([
        os.environ.get("CARGO", "cargo"), "metadata", "--locked",
        *features,
        "--filter-platform", sys.argv[2], "--format-version", "1",
    ]))
    package = "quill_mobile" if android else "quill_web" if web else "power-word-quill"
    collect(metadata, Path(sys.argv[1]), package)
