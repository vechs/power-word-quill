"""Separate release scheduling from runner work using one Actions run attempt."""
import datetime
import json
import sys

NATIVE = {
    "Build " + name: name for name in (
        "macos-arm64", "linux-amd64", "linux-arm64", "windows-amd64", "windows-arm64"
    )
}
BUILD = {"Build the Unix release archive", "Build the native Windows MSVC archive"}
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
    dependencies = [instant(job.get("completed_at")) for job in jobs
                    if job["name"] in ("Prepare shared browser editor", "Check version tag on main")]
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

        yield (platform, elapsed(ready, pickup), elapsed(pickup, setup), duration(TEST), duration(BUILD))


if __name__ == "__main__":
    rows = list(report(json.load(sys.stdin)["jobs"], sys.argv[1] if len(sys.argv) > 1 else None))
    if rows:
        print("Target | Ready to start | Start to first step | Native tests | Build and package")
        print("--- | ---: | ---: | ---: | ---:")
        for row in rows:
            print(" | ".join(row))
