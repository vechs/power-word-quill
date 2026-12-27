"""Measure desktop paging or draw hidden All Sessions frames in GPUI."""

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
    else:
        args = ARCHIVE["with_memory"](args)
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


def frames_binary(release):
    # Keep this special binary out of debug and release packaging directories.
    parent = "release" if release else "dev"
    args = ["cargo", "rustc", "--locked", "-p", "power-word-quill", "--bin", "power-word-quill",
            "--message-format=json-render-diagnostics", "--profile", "pwq-frames",
            "--config", f'profile.pwq-frames.inherits="{parent}"', "--", "--cfg", "pwq_frame_bench"]
    for line in subprocess.check_output(args, text=True).splitlines():
        message = json.loads(line)
        if message.get("executable") and message["target"]["name"] == "power-word-quill":
            return Path(message["executable"])
    sys.exit("Could not find the GPUI frame benchmark.")


def draw(binary, root, sessions):
    env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=str(root))
    args = ARCHIVE["with_memory"]([binary])
    sample = subprocess.run(args, env=env, timeout=300, capture_output=True, text=True)
    result = re.search(r"PWQ_FRAMES ([\d.]+) ([\d.]+) ([\d.]+) ([\d.]+) ([\d.]+) ([\d.]+) (\d+)", sample.stdout)
    if sample.returncode or not result or int(result[7]) != sessions * 1000:
        sys.exit("Unexpected GPUI result. " + sample.stdout + sample.stderr)
    preview, first, median, p95, feeds, delay = map(float, result.groups()[:6])
    peak = re.search(r"peak: (\d+)", sample.stderr)
    rss = f"  {int(peak[1]) / 1048576:.1f} MiB peak memory" if peak else ""
    detail = f"  preview {preview:.1f} ms" if preview else ""
    return f"ready {first:.1f} ms{detail}  draw {median:.2f} ms median  {p95:.2f} ms p95  feeds {feeds:.1f} ms  slowest wake {delay:.1f} ms{rss}"


def benchmark_frames(binary, stress, recover, review=False, update_handoff=False):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        folder = root / "Transcripts" / "Synthetic" / ".callnotes"
        folder.mkdir(parents=True)
        (root / "synthetic-fixture").touch()
        (folder / "synthetic-fixture").touch()
        campaign = dict(id=ARCHIVE["uid"](100), name="Synthetic", serverName="Example",
                        channelMembers=["Alex", "Sam"], gm="Sam")
        (root / "Transcripts" / ".call-notes-campaigns.json").write_text(
            json.dumps({"campaigns": [campaign]}), encoding="utf-8")
        if update_handoff:
            ARCHIVE["synthetic"](folder, 0, 60, public=True)
            env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=str(root), PWQ_UPDATE_HANDOFF_TEST="1")
            run = subprocess.run([binary], env=env, timeout=60, capture_output=True, text=True)
            if run.returncode or "PWQ_HANDOFF approved" not in run.stdout or not (root / "settings.json").is_file():
                sys.exit("Update handoff failed. " + run.stdout + run.stderr)
            print("Update handoff passed")
            return
        if review:
            ARCHIVE["synthetic"](folder, 0, 1000, public=True)
            env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=str(root), PWQ_REVIEW_FRAMES="1")
            run = subprocess.run([binary], env=env, timeout=150, capture_output=True, text=True)
            samples = [row for row in run.stdout.splitlines() if row.startswith("PWQ_REVIEW_FRAMES ")]
            if run.returncode or len(samples) != 4:
                sys.exit("Unexpected review result. " + run.stdout + run.stderr)
            print(*samples, sep="\n")
            return
        for index in range(200 if stress else 5):
            ARCHIVE["synthetic"](folder, index, 1000, public=not recover)
            count = index + 1
            if count in (5, 50, 200):
                for mode in ("initial" if count == 5 else "growth", "warm"):
                    print(f"{count:3} sessions  {mode:7}  {draw(binary, root, count)}", flush=True)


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
                rss = f"{statistics.median(peaks):.1f} MiB peak memory" if all(peaks) else ""
                print(f"{count:3} sessions  {statistics.median(times):9.3f} ms  "
                      f"{statistics.median(rows):6} resident rows  {rss}{detail}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--binary", type=Path, help="Reuse the matching test or GPUI benchmark executable")
    group.add_argument("--release", action="store_true", help="Build an optimised test executable")
    parser.add_argument("--frames", action="store_true", help="Measure hidden GPUI draws in a graphical session")
    parser.add_argument("--stress", action="store_true", help="Include 50 and 200 sessions for --frames")
    parser.add_argument("--recover", action="store_true", help="Also recover missing public feeds on first open")
    scenario = parser.add_mutually_exclusive_group()
    scenario.add_argument("--update-handoff", action="store_true", help="Check Settings and restart with a simulated updater")
    scenario.add_argument("--review", action="store_true", help="With --frames, exercise Rewhisper cards and the paced mixer")
    options = parser.parse_args()
    if (options.review or options.update_handoff) and (not options.frames or options.recover or options.stress):
        parser.error("This scenario requires --frames without --recover or --stress")
    if options.frames:
        benchmark_frames(options.binary.resolve() if options.binary else frames_binary(options.release),
                         options.stress, options.recover, options.review, options.update_handoff)
    elif options.stress or options.recover:
        parser.error("--stress and --recover require --frames")
    else:
        benchmark(options.binary.resolve() if options.binary else build(options.release))
