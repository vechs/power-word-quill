"""Check literal GPUI translation keys and catch duplicate JSON keys before release."""

import json
from pathlib import Path
import re
import unittest

CRATES = Path(__file__).resolve().parents[2] / "crates"
LOCALES = CRATES / "quill" / "locales"
# Dynamic keys and format parameters have dedicated tests in the Rust catalog.
CALL = re.compile(r'\btr\(\s*("(?:[^"\\]|\\.)*")\s*,?\s*\)')


class Translations(unittest.TestCase):
    def read_catalog(self, path):
        def unique(pairs):
            result = {}
            for key, value in pairs:
                self.assertNotIn(key, result, f"{path.name} repeats {key}")
                self.assertTrue(value.strip(), f"{path.name} has a blank value for {key}")
                result[key] = value
            return result

        return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)

    def test_unique_and_complete(self):
        english = self.read_catalog(LOCALES / "en.json")
        for path in sorted(LOCALES.glob("*.json")):
            with self.subTest(locale=path.name):
                self.assertSetEqual(set(english), set(self.read_catalog(path)))

    def test_statically_translated_labels(self):
        english = self.read_catalog(LOCALES / "en.json")
        for app in ("quill", "quill_mobile"):
            for path in sorted((CRATES / app / "src").rglob("*.rs")):
                source = path.read_text(encoding="utf-8")
                for match in CALL.finditer(source):
                    line = source.count("\n", 0, match.start()) + 1
                    key = json.loads(match[1])
                    if key not in english:
                        self.fail(f"{path.relative_to(CRATES)}:{line} missing translation for {key}")


if __name__ == "__main__":
    unittest.main()
