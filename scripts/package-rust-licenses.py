"""Collect source acknowledgements and crate notices for the requested desktop target."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]


def write_credits(destination):
    # Both projects use exactly the same MIT terms as PWQ, with their own attribution.
    template = (ROOT / "LICENSE.md").read_text(encoding="utf-8")
    credits = json.loads((ROOT / "crates/quill/assets/acknowledgements.json").read_text(encoding="utf-8"))
    destination.mkdir(exist_ok=True, parents=True)
    for credit in credits:
        if credit["license"] == "MIT":
            text = template.replace(template.splitlines()[2], credit["copyright"], 1)
            (destination / (credit["name"] + ".txt")).write_bytes(text.encode("utf-8"))


def desktop_dependencies(metadata):
    # Even with --filter-platform, Cargo resolves every workspace member.
    # Follow only the desktop's edges so the portal probe stays Linux-only.
    desktop, = (p["id"] for p in metadata["packages"]
                if p["id"] in metadata["workspace_members"] and p["name"] == "power-word-quill")
    nodes = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
    pending = [desktop]
    seen = set()
    while pending:
        package = pending.pop()
        if package not in seen:
            seen.add(package)
            pending.extend(nodes[package])
    return seen


def collect(metadata, destination):
    dependencies = desktop_dependencies(metadata)
    write_credits(destination)
    packages = []
    for crate in metadata["packages"]:
        if crate["source"] is None or crate["id"] not in dependencies:
            continue
        name = f'{crate["name"]}-{crate["version"]}'
        packages.append(f'{name}\t{crate["license"] or ""}\t{crate["repository"] or ""}\n')
        root = Path(crate["manifest_path"]).parent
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
    if sys.argv[1] == "--notices":
        write_credits(Path(sys.argv[2]))
        sys.exit(0)
    # Read bytes directly to avoid legacy Windows PowerShell pipeline encoding.
    metadata = json.loads(subprocess.check_output([
        os.environ.get("CARGO", "cargo"), "metadata", "--locked",
        "--features", "power-word-quill/live-whisper",
        "--filter-platform", sys.argv[2], "--format-version", "1",
    ]))
    collect(metadata, Path(sys.argv[1]))
