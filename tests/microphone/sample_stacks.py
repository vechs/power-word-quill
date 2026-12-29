"""Exercise macOS sample conversion without macOS or a microphone."""
from pathlib import Path
from runpy import run_path
import unittest

fold = run_path(str(Path(__file__).resolve().parents[2] / "scripts/macos-sample.py"))["fold"]
REPORT = """Call graph:
    13 Thread_001
    + 13 start  (in dyld) + 4
    +   8 infer  (in PWQ) + 200
    +   ! 4 tensor  (in Whisper) + 346
    +   ! 3 tensor  (in Whisper) + 128
    +   5 __psynch_cvwait  (in libsystem_kernel.dylib)
    13 Thread_002
      13 thread_start  (in pthread)
        13 mach_msg2_trap  (in libsystem_kernel.dylib)

Total number in stack (recursive counted multiple, when >=5):
    99 ignored  (in PWQ)
"""


class SampleTests(unittest.TestCase):
    def test_remove_known_waits_and_count_only_self_samples(self):
        stacks, skipped = fold(REPORT.splitlines())
        self.assertEqual(stacks, {"start;infer": 1, "start;infer;tensor": 7})
        self.assertEqual(skipped, 18)

    def test_waits_can_be_retained(self):
        stacks, skipped = fold(REPORT.splitlines(), True)
        self.assertEqual(sum(stacks.values()), 26)
        self.assertEqual(skipped, 0)

    def test_unresolved_blas_runs_count_once_per_stack(self):
        lines = ["Call graph:", "    3 Thread_1", "      3 ???  (in BLAS) + 4",
                 "        3 ???  (in BLAS) + 12"]
        stacks, skipped = fold(lines)
        self.assertEqual(stacks, {"BLAS (unknown symbol)": 3})
        self.assertEqual(skipped, 0)

    def test_missing_call_tree(self):
        with self.assertRaises(ValueError):
            fold(["No samples"])


if __name__ == "__main__":
    unittest.main()
