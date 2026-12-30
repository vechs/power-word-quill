"""Reuse the generated JS and Wasm pair for one unchanged Cargo product."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZIP_STORED, ZipFile

BINDGEN = ["wasm-bindgen", "--target", "web", "--no-typescript", "--remove-name-section",
           "--remove-producers-section"]
OPT = ["wasm-opt", "-Oz", "--enable-bulk-memory", "--enable-sign-ext", "--enable-mutable-globals",
       "--enable-nontrapping-float-to-int", "--enable-reference-types", "--enable-multivalue"]
CACHE = Path(".build/wasm-products")


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def fingerprint(source, optimise):
    tools = []
    for command in ([BINDGEN, OPT] if optimise else [BINDGEN]):
        binary = shutil.which(command[0])
        if not binary:
            raise SystemExit(f"Missing {command[0]}")
        version = subprocess.check_output([binary, "--version"], text=True)
        tools.append([command, digest(Path(binary)), version])
    env = {k: v for k, v in os.environ.items() if k.startswith(("WASM_BINDGEN_", "BINARYEN_"))}
    inputs = [digest(Path(__file__)), source.name, digest(source), tools, env]
    return sha256(json.dumps(inputs, sort_keys=True).encode()).hexdigest()


def manifest(key, files):
    return "\n".join([key, *(digest(file) for file in files)]).encode()


def restore(cache, key, files):
    # Read only the expected names. Never extract paths from an Actions cache.
    try:
        with ZipFile(cache) as archive:
            if archive.namelist() != ["manifest", *(file.name for file in files)]:
                return False
            if any(entry.compress_type != ZIP_STORED or entry.file_size > 256 * 1024**2
                   for entry in archive.infolist()):
                return False
            if archive.getinfo("manifest").file_size > 1024:
                return False
            saved = archive.read("manifest")
            if not saved.startswith(key.encode() + b"\n"):
                return False
            for file in files:
                file.write_bytes(archive.read(file.name))
            return saved == manifest(key, files)
    except (OSError, BadZipFile, ValueError, RuntimeError):
        return False


def store(cache, key, files):
    try:
        cache.parent.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=cache.parent) as directory:
            pending = Path(directory) / cache.name
            with ZipFile(pending, "w") as archive:
                archive.writestr("manifest", manifest(key, files))
                for file in files:
                    archive.write(file, file.name)
            pending.replace(cache)
    except OSError as error:
        print(f"Skipping Wasm cache write ({error})", file=sys.stderr)


def build(source, output, optimise):
    target = "web" if source.stem == "quill_web" else output.name
    cache = CACHE / f"{target}.zip"
    clean = os.environ.get("PWQ_CLEAN_BUILD") == "true"
    key = None if clean else fingerprint(source, optimise)
    output.mkdir(parents=True, exist_ok=True)
    # Keep dist free of cache metadata and never publish a failed optimisation.
    with TemporaryDirectory(dir=output) as directory:
        stage = Path(directory)
        wasm = stage / f"{source.stem}_bg.wasm"
        files = [stage / f"{source.stem}.js", wasm]
        if not clean and restore(cache, key, files):
            print(f"Reusing verified {target} Wasm and JavaScript")
        else:
            for file in files:
                file.unlink(missing_ok=True)
            subprocess.run([*BINDGEN, "--out-dir", stage, source], check=True)
            if optimise:
                subprocess.run([*OPT, wasm, "-o", wasm], check=True)
            if set(stage.iterdir()) != set(files):
                raise SystemExit("Unexpected wasm-bindgen products. Check packaging before publishing.")
            if not clean:
                store(cache, key, files)
        for file in files:
            file.replace(output / file.name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--optimise", action="store_true")
    args = parser.parse_args()
    build(args.source, args.output, args.optimise)
