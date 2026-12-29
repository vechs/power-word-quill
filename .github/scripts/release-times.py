"""Separate release scheduling from runner work using one Actions run attempt."""
import argparse
import datetime
import json
import sys

NATIVE = {
    "Build " + name: name for name in (
        "macos-arm64", "linux-amd64", "linux-arm64", "windows-amd64", "windows-arm64"
    )
}
BUILD = {"Build the Unix release archive", "Build the native Windows MSVC archive"}
NATIVE_PREP = {"Prepare native libraries"}
EDITOR_WAIT = {"Wait for the browser editor in this workflow run"}
TEST = {"Test the recorded microphone and Rust suites before packaging", "Test the native PipeWire frame reader"}


def instant(value):
    if value:
        return datetime.datetime.fromisoformat(value.replace("Z", "+00:00"))
    return None


def elapsed(start, end):
    if start is None or end is None or start > end:
        return "—"
    return f"{int((end - start).total_seconds())}s"


def report(jobs, target=None):
    # Older runs waited for the editor before scheduling the desktop matrix.
    ready_after = {"Check version tag on main"}
    if not any(step["name"] in EDITOR_WAIT for job in jobs for step in job.get("steps", [])):
        ready_after.add("Prepare shared browser editor")
    dependencies = [instant(job.get("completed_at")) for job in jobs if job["name"] in ready_after]
    for job in jobs:
        platform = NATIVE.get(job["name"])
        if not platform or target and platform != target:
            continue
        steps = [s for s in job.get("steps", []) if s.get("conclusion") != "skipped"]
        ready = max(filter(None, [*dependencies, instant(job.get("created_at"))]), default=None)
        pickup = instant(job.get("started_at"))
        setup = min(filter(None, [instant(s.get("started_at")) for s in steps]), default=None)

        def duration(names):
            for step in steps:
                if step["name"] in names:
                    return elapsed(instant(step.get("started_at")), instant(step.get("completed_at")))
            return "—"

        yield (platform, elapsed(ready, pickup), elapsed(pickup, setup), duration(NATIVE_PREP),
               duration(EDITOR_WAIT), duration(TEST), duration(BUILD))


def measurements(jobs):
    """Use successful jobs only. Wall time includes queues but never sums overlapping jobs."""
    by_name = {job["name"]: job for job in jobs if job.get("conclusion") == "success"}
    times = {}

    def interval(label, first, last):
        start = instant(first.get("started_at"))
        end = instant(last.get("completed_at"))
        if start and end and end >= start:
            times[label] = int((end - start).total_seconds())

    start = by_name.get("Check version tag on main", {})
    interval("Through publication", start, by_name.get("Publish verified tag", {}))
    interval("Through checksum verification", start, by_name.get("Verify all six uploaded checksums", {}))
    if all(name in by_name for name in NATIVE):
        last = max((by_name[name] for name in NATIVE), key=lambda job: job["completed_at"])
        interval("Through last desktop upload", start, last)
    for name in ("Prepare shared browser editor", *NATIVE, "Test macOS ARM64", "Build Android ARM64",
                 "Server release / Build the shared hybrid portal",
                 "Server release / Server and worker integration"):
        job = by_name.get(name, {})
        interval(name, job, job)
        for step in job.get("steps", []):
            if step["name"] == "Test disposable workspaces, publication, recordings and workers" and step.get("conclusion") == "success":
                interval("Server integration suites and Node tests", step, step)
    return times


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", nargs="?", choices=NATIVE.values())
    parser.add_argument("--baseline", type=argparse.FileType("r"), help="Earlier Actions jobs JSON")
    args = parser.parse_args()
    jobs = json.load(sys.stdin)["jobs"]
    rows = list(report(jobs, args.target))
    if rows:
        print("Target | Ready to start | Start to first step | Native preparation | Editor wait | Native tests | Build and package")
        print("--- | ---: | ---: | ---: | ---: | ---: | ---:")
        for row in rows:
            print(" | ".join(row))
    if args.baseline:
        old = measurements(json.load(args.baseline)["jobs"])
        new = measurements(jobs)
        print("\nPhase | Baseline | Current | Change")
        print("--- | ---: | ---: | ---:")
        for label, seconds in old.items():
            if label in new:
                print(f"{label} | {seconds}s | {new[label]}s | {new[label] - seconds:+d}s")
            else:
                print(f"{label} | {seconds}s | — | —")
