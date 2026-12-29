"""Separate extra link measurements from elapsed time for one compiler probe."""
import json
import os
from pathlib import Path
from statistics import median


def report(path):
    wall, rss = map(float, (path / "elapsed.txt").read_text().split())
    data = json.loads((path / "links.json").read_text())
    cold, *warm = data["runs"]
    print((path / "compiler.txt").read_text().splitlines()[0])
    print(f'\nBuild excluding six extra links {wall - sum(r["seconds"] for r in warm):.2f}s')
    print(f'\nPeak process RSS {rss / 1024:.0f} MiB. First default link {cold["seconds"]:.3f}s. Flags {data["flags"]}')
    for name in ("default", "mold"):
        runs = [r for r in warm if r["linker"] == name]
        print(f'\n{name} warm median {median(r["seconds"] for r in runs):.3f}s, {runs[0]["size"]} bytes')


if __name__ == "__main__":
    report(Path(os.environ["RUNNER_TEMP"]))
