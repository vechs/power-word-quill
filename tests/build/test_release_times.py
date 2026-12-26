"""Synthetic GitHub job and step clocks. No runner or token required."""
from pathlib import Path
import runpy
import unittest

report = runpy.run_path(str(Path(__file__).resolve().parents[2] / ".github/scripts/release-times.py"))["report"]


def stamp(time):
    return f"2026-01-01T00:{time}Z"


class Timing(unittest.TestCase):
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
        self.assertEqual(rows, [("macos-arm64", "240s", "7s", "120s", "600s")])

    def test_no_runner_or_build_must_not_look_instantaneous(self):
        jobs = [{"name": "Build linux-arm64"}, {"name": "Build windows-arm64", "steps": []}]
        self.assertEqual(list(report(jobs, "windows-arm64")), [("windows-arm64", "—", "—", "—", "—")])


if __name__ == "__main__":
    unittest.main()
