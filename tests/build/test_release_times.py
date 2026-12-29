"""Synthetic GitHub job and step clocks. No runner or token required."""
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest

scripts = Path(__file__).resolve().parents[2] / ".github/scripts"
timings = runpy.run_path(str(scripts / "release-times.py"))
report = timings["report"]


def stamp(time):
    return f"2026-01-01T00:{time}Z"


class Timing(unittest.TestCase):
    def test_parallel_mac_tests_have_their_own_interval(self):
        tests = {"name": "Test macOS ARM64", "started_at": stamp("00:01"),
                 "completed_at": stamp("05:01"), "conclusion": "success"}
        self.assertEqual(timings["measurements"]([tests]), {"Test macOS ARM64": 300})

    def test_comparison_counts_overlapping_jobs_once_and_ignores_failures(self):
        start = {"name": "Check version tag on main", "started_at": stamp("00:01"), "conclusion": "success"}
        matrix = [{"name": name, "started_at": stamp("00:05"), "completed_at": stamp("01:30"),
                   "conclusion": "success"} for name in timings["NATIVE"]]
        matrix[-1]["completed_at"] = stamp("01:40")
        measure = timings["measurements"]
        self.assertEqual(measure([start, *matrix])["Through last desktop upload"], 99)
        matrix[0]["conclusion"] = "failure"
        partial = measure([start, *matrix])
        self.assertNotIn("Through last desktop upload", partial)
        self.assertNotIn(matrix[0]["name"], partial)

    def test_prerequisites_are_excluded_and_skipped_steps_ignored(self):
        rows = list(report([
            {"name": "Prepare shared browser editor", "completed_at": stamp("05:00")},
            {"name": "Build macos-arm64", "created_at": stamp("00:00"),
             "started_at": stamp("09:00"), "steps": [
                 {"name": "Set up job", "started_at": stamp("09:07")},
                 {"name": "Test the recorded microphone and Rust suites before packaging",
                  "started_at": stamp("09:12"), "completed_at": stamp("11:12")},
                 {"name": "Build the native Windows MSVC archive", "conclusion": "skipped"},
                 {"name": "Build the Unix release archive", "started_at": stamp("11:13"),
                  "completed_at": stamp("21:13")},
             ]},
        ]))
        self.assertEqual(rows, [("macos-arm64", "240s", "7s", "—", "—", "120s", "600s")])

    def test_parallel_build_reports_runner_and_editor_wait_separately(self):
        rows = list(report([
            {"name": "Check version tag on main", "completed_at": stamp("00:10")},
            {"name": "Prepare shared browser editor", "completed_at": stamp("03:00")},
            {"name": "Build linux-arm64", "created_at": stamp("00:00"),
             "started_at": stamp("00:12"), "steps": [
                 {"name": "Prepare native libraries", "started_at": stamp("00:15"),
                  "completed_at": stamp("02:00")},
                 {"name": "Wait for the browser editor in this workflow run",
                  "started_at": stamp("02:00"), "completed_at": stamp("03:01")},
             ]},
        ]))
        self.assertEqual(rows, [("linux-arm64", "2s", "3s", "105s", "61s", "—", "—")])

    def test_no_runner_or_build_must_not_look_instantaneous(self):
        jobs = [{"name": "Build linux-arm64"}, {"name": "Build windows-arm64", "steps": []}]
        self.assertEqual(list(report(jobs, "windows-arm64")), [("windows-arm64", "—", "—", "—", "—", "—", "—")])


class EditorWait(unittest.TestCase):
    def wait(self, scenario, attempt=1):
        with tempfile.TemporaryDirectory() as folder:
            gh = Path(folder) / "gh"
            gh.write_text("""#!/bin/bash
set -eu
case "$2" in
    'repos/fixture/repo/actions/runs/123/jobs?filter=latest&per_page=100')
        case "$SCENARIO" in
            transient) if [[ ! -f first ]]; then touch first; exit 1; fi; echo success ;;
            pending) echo in_progress ;;
            retry) ;;
            failure) echo failure ;;
            *) echo success ;;
        esac ;;
    'repos/fixture/repo/actions/runs/123/artifacts?name=web-editor')
        if [[ $SCENARIO == expired ]]; then
            echo expired
        elif [[ $SCENARIO == race && ! -f seen ]]; then
            touch seen
        else
            printf '45\\r\\n'
        fi ;;
    *) exit 1 ;;
esac
""")
            gh.chmod(0o755)
            sleep = Path(folder) / "sleep"
            sleep.write_text("#!/bin/bash\nexit 0\n")
            sleep.chmod(0o755)
            env = dict(os.environ, PATH=folder + os.pathsep + os.environ["PATH"],
                       GITHUB_RUN_ID="123", GITHUB_RUN_ATTEMPT=str(attempt),
                       GITHUB_REPOSITORY="fixture/repo", SCENARIO=scenario)
            return subprocess.run(["bash", scripts / "wait-web.sh"], cwd=folder,
                                  env=env, capture_output=True, text=True, timeout=20)

    def test_successful_upload_and_partial_retries(self):
        for scenario, attempt in [("race", 1), ("retry", 2), ("transient", 1)]:
            result = self.wait(scenario, attempt)
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_failed_producer_or_timeout_stops_packaging(self):
        for scenario, message in [("failure", "failure"), ("pending", "Timed out"), ("expired", "Rerun all jobs")]:
            result = self.wait(scenario)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()
