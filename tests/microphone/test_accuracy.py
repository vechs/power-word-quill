"""Synthetic alignment regressions, independent of the speech synthesiser."""
import unittest

from accuracy import counters, evaluate


class AlignmentTest(unittest.TestCase):
    def test_mixed_errors(self):
        evidence = counters()
        self.assertEqual(evaluate("I found Lark.", [{
            "text": "Now I found Lock.",
            "words": [
                {"text": "Now", "confidence": 0.9},
                {"text": "I", "confidence": 0.9},
                {"text": "found", "confidence": 0.65},
                {"text": "Lock.", "confidence": 0.6, "alternatives": ["Lark,"]},
            ]
        }], evidence), 2)
        self.assertEqual(evidence["underlined"], [1, 1])
        self.assertEqual(evidence["higher"], [1, 3])
        self.assertEqual(evidence["offered_correct_spelling"], 1)

    def test_legacy_unscored_and_missing(self):
        evidence = counters()
        self.assertEqual(evaluate("Which door?", [{"text": "door."}], evidence), 1)
        self.assertEqual(evidence["unscored"], [0, 1])
        self.assertEqual(evidence["deletions"], 1)
        self.assertEqual(evaluate("", [{"text": "[BLANK_AUDIO]"}], evidence), 0)


if __name__ == "__main__":
    unittest.main()
