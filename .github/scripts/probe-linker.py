#!/usr/bin/env python3
"""Replay only the final Linux link while rustc's exact object files still exist."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def arguments(original, linker):
    if linker == "default":
        return original
    return [arg for arg in original if not arg.startswith("-fuse-ld=")] + ["-fuse-ld=mold"]


def probe(original):
    output = Path(original[original.index("-o") + 1])
    results = []
    # One cold default link, then three paired warm links in alternating order.
    # Always leave rustc with the unmodified default linker result.
    for linker in ("default", "mold", "default", "default", "mold", "mold", "default"):
        start = time.monotonic()
        subprocess.run(["cc", *arguments(original, linker)], check=True)
        results.append(dict(linker=linker, seconds=time.monotonic() - start, size=output.stat().st_size))
    path = Path(os.environ["RUNNER_TEMP"]) / "links.json"
    path.write_text(json.dumps(dict(runs=results, flags=[a for a in original if a.startswith("-fuse-ld=")])))
    print(path.read_text(), file=sys.stderr)


if __name__ == "__main__":
    probe(sys.argv[1:])
