"""Plan, stage or check the Whisper weights selected for a desktop package."""
import argparse
import filecmp
import hashlib
import json
import os
from pathlib import Path
import shutil
from zipfile import ZipFile


def selected(catalogue, request):
    names = {model["name"].lower() for model in catalogue["models"]}
    options = {item.strip().lower() for item in request.split(",") if item.strip()}
    if options == {"all"}:
        options = names
    if options - names:
        raise SystemExit("PWQ_WHISPER_MODELS expects small,medium,turbo,large or all")
    options.add("small")
    return [m for m in catalogue["models"] if m["name"].lower() in options]


def verify(directory, models):
    expected = {m["file"] for m in models}
    actual = {p.name for p in directory.iterdir() if p.name.startswith("ggml-") and p.name.endswith(".bin")}
    if actual != expected:
        raise SystemExit(f"Unexpected Whisper model set: {actual} (expected {expected})")
    for model in models:
        digest = hashlib.sha256()
        with (directory / model["file"]).open("rb") as data:
            for block in iter(lambda: data.read(1024 * 1024), b""):
                digest.update(block)
        if digest.hexdigest() != model["sha256"]:
            raise SystemExit(f"Invalid Whisper model: {model['file']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--stage", type=Path, nargs=2, metavar=("CACHE", "DEST"))
    mode.add_argument("--verify", type=Path, metavar="DIRECTORY_OR_WINDOWS_ZIP")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    catalogue = json.loads((root / "crates/quill_core/src/models.json").read_text(encoding="utf-8"))
    models = selected(catalogue, os.environ.get("PWQ_WHISPER_MODELS", ""))
    if args.stage:
        cache, dest = args.stage
        # The signed Mac bundle is reused. Remove only obsolete managed weights.
        for entry in catalogue["models"]:
            target = dest / entry["file"]
            if entry not in models:
                target.unlink(missing_ok=True)
            else:
                source = cache / entry["file"]
                if not target.is_file() or not filecmp.cmp(source, target, shallow=False):
                    shutil.copyfile(source, target)
    elif args.verify:
        if args.verify.is_dir():
            verify(args.verify, models)
        else:
            from zipfile import Path as ZipPath
            with ZipFile(args.verify) as archive:
                verify(ZipPath(archive) / args.verify.stem / "models", models)
    else:
        # The existing shell and PowerShell fetchers verify every cached download.
        for model in models:
            print(model["file"], catalogue["base"] + model["file"], model["sha256"])


if __name__ == "__main__":
    main()
