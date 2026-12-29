"""Synthetic GitHub REST metadata exercises the offline Actions profiler."""
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

profile = runpy.run_path(str(Path(__file__).resolve().parents[2] / "scripts/profile-actions.py"))


def job(identifier, name, start, end):
    return dict(id=identifier, name=name, start=start, end=end, seconds=end-start,
                result="success", steps=[])


def run(jobs):
    end = max(j["end"] for j in jobs)
    return dict(job(42, "workflow", 10, end), jobs=jobs, sha="abc", attempt=1)


class ActionsTests(unittest.TestCase):
    def test_parallel_release(self):
        jobs = [
            job(1, "Check version tag on main", 11, 13),
            job(2, "Prepare shared browser editor", 14, 19),
            job(3, "Build macos-arm64", 14, 21),
            job(4, "Test macOS ARM64", 20, 24),
            job(5, "Verify all six uploaded checksums", 25, 27),
            job(6, "Publish verified tag", 27, 30),
        ]
        data = profile["summary"]([run(jobs)])
        self.assertEqual(data["estimated_chain"], [1, 2, 4, 5, 6])
        self.assertEqual(data["wall_seconds"], 20)
        self.assertEqual(data["occupied_seconds"], 17)
        self.assertEqual(data["job_seconds"], 23)
        self.assertEqual(data["peak_jobs"], 2)
        for extra in [run(jobs), dict(run(jobs), id=43, sha="def")]:
            with self.assertRaises(ValueError):
                profile["summary"]([run(jobs), extra])

    def test_server_publish_waits_for_images_and_checks(self):
        jobs = [
            job(1, "Build the shared hybrid portal", 11, 15),
            job(2, "Server and worker integration", 16, 19),
            job(3, "images / Build server on Linux amd64", 20, 25),
            job(4, "Publish both multi-architecture images", 27, 30),
        ]
        self.assertEqual(profile["chain"](run(jobs)), [1, 3, 4])
        jobs[1]["end"] = 26
        self.assertEqual(profile["chain"](run(jobs)), [1, 2, 4])
        jobs[1]["end"] = 19
        self.assertEqual(profile["chain"](run(jobs[1:])), [2, 3, 4])

    def test_collect_attempt_excludes_private_metadata(self):
        start = "2026-01-01T00:00:00Z"
        metadata = dict(conclusion="success", run_attempt=2, head_sha="abc", name="check",
                        created_at=start, run_started_at="2026-01-01T00:00:05Z")
        record = dict(metadata, id=10, started_at="2026-01-01T00:00:06Z", steps=[],
                      completed_at="2026-01-01T00:00:08Z", actor="unrelated metadata")
        fetch = profile["fetch"]
        with patch.dict(fetch.__globals__, api=lambda path: (
            [{"jobs": [{"conclusion": "skipped"}]}, {"jobs": [record]}]
            if "/jobs?" in path else [metadata]
        )):
            self.assertEqual(fetch("owner/repo", 42, 2)["seconds"], 3)
            self.assertNotIn("actor", str(fetch("owner/repo", 42, 2)))
            with self.assertRaises(ValueError):
                fetch("owner/repo", 42, 1)
            record["conclusion"] = "failure"
            with self.assertRaises(ValueError):
                fetch("owner/repo", 42, 2)

    def test_offline_chart_escapes_action_labels(self):
        task = job(72, 'Check <script> "', 11, 22)
        task["steps"] = [job(1, "<script>", 12, 13), job(2, "short", 14, 14)]
        runs = [run([task])]
        page = profile["chart"]("owner/repo", runs, profile["summary"](runs))
        self.assertNotIn("<script>", page)
        self.assertIn("&lt;script&gt; &quot;", page)
        self.assertIn('<details class="path">', page)
        self.assertIn("<span>short</span>", page)

    def test_otlp_parentage_and_duplicate_step_names(self):
        task = job(81, "compile", 11, 22)
        task["steps"] = [dict(job(i, name, 12+i, 13+i), number=i)
                         for i, name in enumerate(["one", "one", "one-1"])]
        data = profile["otlp"]("owner/repo", [run([task])])
        spans = data["resourceSpans"][0]["scopeSpans"][0]["spans"]
        self.assertEqual(len({s["traceId"] for s in spans}), 1)
        self.assertEqual(len({s["spanId"] for s in spans}), 5)
        self.assertEqual(spans[0]["startTimeUnixNano"], "10000000000")
        self.assertNotIn("parentSpanId", spans[0])
        self.assertEqual(spans[1]["parentSpanId"], spans[0]["spanId"])
        for s in spans[2:]:
            self.assertEqual(s["parentSpanId"], spans[1]["spanId"])
            self.assertRegex(s["spanId"], "^[0-9a-f]{16}$")
            self.assertRegex(s["traceId"], "^[0-9a-f]{32}$")


if __name__ == "__main__":
    unittest.main()
