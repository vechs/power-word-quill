"""Collect bundled crate notices from target-filtered cargo metadata on stdin."""
import json
from pathlib import Path
import shutil
import subprocess
import sys


def collect(metadata, destination):
    destination.mkdir(exist_ok=True, parents=True)
    packages = []
    for crate in metadata["packages"]:
        if crate["source"] is None:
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
    if len(sys.argv) == 3:
        # Bypass legacy Windows PowerShell's non-UTF-8 pipeline encoding.
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--manifest-path", "crates/quill/Cargo.toml",
            "--features", "live-whisper", "--filter-platform", sys.argv[2], "--format-version", "1",
        ]))
    else:
        metadata = json.load(sys.stdin)
    collect(metadata, Path(sys.argv[1]))
