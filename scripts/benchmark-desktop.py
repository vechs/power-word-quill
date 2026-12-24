"""Measure warm All Sessions desktop data and grouping, excluding GPUI rendering."""

import argparse
import json
import os
from pathlib import Path
import re
import runpy
import statistics
import subprocess
import sys
import tempfile

ARCHIVE = runpy.run_path(str(Path(__file__).with_name("benchmark-archive.py")))
TEST = "ui::timeline::page_bench::warm_timeline"


def build(release):
    args = ["cargo", "test", "--locked", "-p", "power-word-quill", "--no-run",
            "--message-format=json-render-diagnostics"]
    if release:
        args.append("--release")
    output = subprocess.check_output(args, text=True)
    for line in output.splitlines():
        message = json.loads(line)
        if message.get("executable") and message["target"]["name"] == "power-word-quill":
            return Path(message["executable"])
    sys.exit("Could not find the desktop test binary.")


def run(binary, folder, sessions, prime=False):
    env = dict(os.environ, PWQ_BENCH_DIR=str(folder), PWQ_BENCH_SESSIONS=str(sessions))
    args = [binary, TEST, "--exact", "--ignored", "--nocapture"]
    if prime:
        env["PWQ_BENCH_PRIME"] = "1"
    elif sys.platform in ("darwin", "linux"):
        args = [sys.executable, "-c", ARCHIVE["MEASURE"], *args]
    child = subprocess.run(args, env=env, capture_output=True, text=True)
    if child.returncode:
        sys.exit(child.stdout + child.stderr)
    if prime:
        return
    sample = re.search(r"PWQ_DESKTOP ([\d.]+) (\d+)", child.stdout)
    if not sample:
        sys.exit(f"Missing {TEST} result in {child.stdout}")
    peak = re.search(r"peak: (\d+)", child.stderr)
    page = re.search(r"PWQ_PAGE ([\d.]+) ([\d.]+)", child.stdout)
    return (float(sample[1]), int(sample[2]), int(peak[1]) / 1048576 if peak else None,
            float(page[1]) if page else None, float(page[2]) if page else None)


def benchmark(binary):
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "synthetic-fixture").touch()
        for session in range(200):
            ARCHIVE["synthetic"](folder, session, 1000)
            count = session + 1
            if count in (5, 50, 200):
                # Keep index creation out of both the timer and peak RSS.
                run(binary, folder, count, prime=True)
                samples = [run(binary, folder, count) for _ in range(3)]
                times, rows, peaks, first, jumps = zip(*samples)
                detail = (f"  {statistics.median(first):.3f} ms preview  "
                          f"{statistics.median(jumps):.3f} ms page" if first[0] else "")
                rss = f"{statistics.median(peaks):.1f} MiB peak RSS" if peaks[0] else ""
                print(f"{count:3} sessions  {statistics.median(times):9.3f} ms  "
                      f"{statistics.median(rows):6} resident rows  {rss}{detail}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--binary", type=Path, help="Use an existing desktop test executable")
    group.add_argument("--release", action="store_true", help="Build an optimised test executable")
    options = parser.parse_args()
    benchmark(options.binary.resolve() if options.binary else build(options.release))
