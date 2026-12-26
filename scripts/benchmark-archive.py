"""Run the archive-scale release example on disposable synthetic session journals."""

from contextlib import nullcontext
import argparse
import json
import re
import statistics
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path


def uid(i):
    return str(uuid.UUID(int=i))


DIALOGUE = "We should return to the lighthouse."
WORDS = [
    dict(text=w, start_ms=i * 400, end_ms=i * 400 + 355, confidence=0.93)
    for i, w in enumerate(DIALOGUE.split())
]


def synthetic(folder, session, count, *, public=False):
    sid = uid(10_000_000 + session)
    package = folder / (sid.upper() + ".session")
    package.mkdir()
    # Keep all 200 sessions in the past so scheduled publication can drain.
    start = 600_000_000 + session * 604_800
    first = 1_000_000 + session * count
    path = package / "feed-journal.jsonl"
    feed_path = folder.parent / (sid.upper() + ".jsonl")
    output = feed_path.open("w", encoding="utf-8", newline="\n") if public else nullcontext()
    with output as feed, path.open("w", encoding="utf-8", newline="\n") as f:
        for i in range(count):
            lid = uid(first + i)
            actor = None if i % 10 == 0 else "Mara"
            line = dict(
                id=lid, session=sid, sessionStart=start, time=start + 10 * i,
                speaker="Alex", source="Discord", text=DIALOGUE, words=WORDS,
                durationMs=2400, actor=actor, originalText=None,
                speakerDurationsMs=None, audioSessionID=None, recordingOffset=i * 10,
            )
            record = dict(
                seq=i + 1, type="speech", start_ms=i * 10000, end_ms=i * 10000 + 2400,
                speaker="Alex", actor=actor, text=DIALOGUE, words=WORDS,
                recording_offset_ms=i * 10000,
            )
            entry = dict(lineID=lid, line=line, record=record, publishAt=start + 10 * i + 3)
            print(json.dumps(entry, separators=(",", ":")), file=f)
            if feed:
                print(json.dumps(entry["record"], separators=(",", ":")), file=feed)
        for k in range(count // 10):
            edit = dict(type="correction", seq=count + k + 1, ref=10 * k + 1, actor="Mara")
            entry = dict(lineID=uid(first + 10 * k), record=edit, publishAt=start + count * 10 + 1)
            print(json.dumps(entry, separators=(",", ":")), file=f)
            if feed:
                print(json.dumps(entry["record"], separators=(",", ":")), file=feed)
    return path.stat().st_size


def with_memory(args):
    """Run a single process so earlier children cannot affect the peak."""
    if sys.platform in ("darwin", "linux", "win32"):
        return [sys.executable, Path(__file__).with_name("benchmark-memory.py"), *args]
    return args


def measure(binary, folder, count, mode):
    args = [binary, folder, str(count), mode]
    args = with_memory(args)
    run = subprocess.run(args, capture_output=True, text=True)
    if run.returncode:
        sys.exit(run.stderr)
    rss = re.search(r"peak: (\d+)", run.stderr)
    peak = int(rss[1]) / 1048576 if rss else None
    return statistics.median(map(float, run.stdout.split())), peak


def memory_label(peak):
    return f"  {peak:5.1f} MiB" if peak else ""


def stress(binary):
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        (folder / "synthetic-fixture").touch()
        total = 0
        for session in range(200):
            total += synthetic(folder, session, 1000)
            if session + 1 in (1, 10, 100, 200):
                print("sessions", session + 1, "MiB", round(total / 1048576, 1), flush=True)
                journal = folder / (uid(10_000_000 + session).upper() + ".session") / "feed-journal.jsonl"
                original = journal.read_bytes()
                for mode in ("raw", "cold", "page", "stream", "full", "edit", "search"):
                    value, peak = measure(binary, folder, (session + 1) * 1000, mode)
                    print(mode, value, "ms" + memory_label(peak), flush=True)
                cache = folder / "campaign.sqlite3"
                print("cache MiB", round(cache.stat().st_size / 1048576, 1), flush=True)
                cache.unlink()
                journal.write_bytes(original)


def transfer(binary):
    """Measure real ZIP export and import, each in a fresh process."""
    for sessions in (5, 25, 100):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / ".callnotes"
            folder.mkdir()
            (folder / "synthetic-fixture").touch()
            for session in range(sessions):
                synthetic(folder, session, 1000, public=True)
            print("sessions", sessions, flush=True)
            for mode in ("export", "restore"):
                elapsed, peak = measure(binary, folder, sessions * 1000, mode)
                print(mode, elapsed, "ms" + memory_label(peak), flush=True)


def typical(binary):
    """Watch the same index grow throughout each independent trial."""
    samples = {}
    peaks = {}

    def time_read(label, count, mode):
        elapsed, peak = measure(binary, folder, count, mode)
        if peak:
            peaks.setdefault(label, []).append(peak)
        samples.setdefault(label, []).append(elapsed)

    for _ in range(5):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "synthetic-fixture").touch()
            for session in range(3):
                synthetic(folder, session, 1000)
            time_read("3 sessions, raw full replay", 3000, "raw")
            time_read("3 sessions, cold index + first page", 3000, "cold")
            time_read("3 sessions, warm full read", 3000, "full")
            time_read("3 sessions, warm compact stream", 3000, "stream")

            # A completed new session can be discovered all at once at Stop.
            synthetic(folder, 3, 1000)
            time_read("4th session, first refresh", 1000, "refresh-" + uid(10_000_003))

            # Alternatively, requests can refresh a journal during capture.
            synthetic(folder, 4, 1000)
            sid = uid(10_000_004)
            journal = folder / (sid.upper() + ".session") / "feed-journal.jsonl"
            records = journal.read_bytes().splitlines(keepends=True)
            journal.write_bytes(b"".join(records[:990]))
            time_read("5th session, first 990 lines", 990, "refresh-" + sid)
            with journal.open("ab") as output:
                output.write(records[990])
            time_read("One new line, 991 rows", 991, "refresh-" + sid)
            with journal.open("ab") as output:
                output.writelines(records[991:1000])
            time_read("Nine more lines, 1000 rows", 1000, "refresh-" + sid)
            with journal.open("ab") as output:
                output.writelines(records[1000:])
            time_read("100 actor corrections", 1000, "refresh-" + sid)

            first = uid(10_000_000)
            journal = folder / (first.upper() + ".session") / "feed-journal.jsonl"
            patch = dict(lineID=uid(1_000_000), record=dict(
                seq=1101, type="correction", ref=1, text="Signal lantern"), publishAt=700_012_000)
            with journal.open("ab") as output:
                output.write((json.dumps(patch) + "\n").encode())
            time_read("One correction in session 1", 1000, "refresh-" + first)
            time_read("5 sessions, raw full replay", 5000, "raw")
            time_read("5 sessions, warm full read", 5000, "full")
            time_read("5 sessions, warm compact stream", 5000, "stream")
    for label, times in samples.items():
        rss = memory_label(statistics.median(peaks[label])) if peaks.get(label) else ""
        print(f"{label:40} {statistics.median(times):7.3f} ms{rss}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    operation = parser.add_mutually_exclusive_group()
    operation.add_argument("--stress", action="store_const", dest="run", const=stress,
                           help="Run the 1–200 session rebuild comparison")
    operation.add_argument("--transfer", action="store_const", dest="run", const=transfer,
                           help="Export and restore 5, 25 and 100 text sessions")
    parser.set_defaults(run=typical)
    args = parser.parse_args()
    args.run(args.binary.resolve())
