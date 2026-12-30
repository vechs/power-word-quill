"""Synthetic overlapping Cargo builds and folded stack fixtures."""
import json
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

scripts = Path(__file__).resolve().parents[2] / "scripts"
profile = runpy.run_path(str(scripts / "profile-compiler.py"))


def fold(units):
    return profile["cargo_stacks"]("<script>const UNIT_DATA = " + json.dumps(units) + ";</script>")


class CompilerProfile(unittest.TestCase):
    def test_desktop_binary(self):
        units = [dict(name="power-word-quill", target=" bin", duration=0.7, sections=None)]
        self.assertEqual(fold(units).strip(), "Cargo;PWQ;power-word-quill bin 700")

    def test_parallel_units_and_section_gaps(self):
        units = [
            dict(name="quill_portal", target="", start=0, duration=1, sections=[
                ["frontend", dict(start=0, end=0.3)], ["codegen", dict(start=0.4, end=0.9)]]),
            dict(name="syn", target=" build-script", start=0, duration=0.7, sections=None),
        ]
        self.assertEqual(fold(units).splitlines(), [
            "Cargo;Dependencies;syn build-script 700",
            "Cargo;PWQ;quill_portal 200",
            "Cargo;PWQ;quill_portal;codegen 500",
            "Cargo;PWQ;quill_portal;frontend 300",
        ])

    def test_fail_closed_on_unknown_format_or_bad_durations(self):
        with self.assertRaises(ValueError):
            profile["cargo_stacks"]("no data")
        with self.assertRaises(ValueError):
            fold([])
        with self.assertRaises(ValueError):
            fold([dict(name="syn", target="", duration=1, sections=[
                ["frontend", dict(start=0, end=0.6)], ["codegen", dict(start=0.5, end=1)]])])

    @patch("subprocess.check_output", return_value="entry\nfoo<[i32; 8]>\n")
    def test_rust_array_syntax_does_not_split_a_stack(self, _):
        self.assertEqual(profile["demangle"]("entry;symbol 5\n"), "entry;foo<[i32, 8]> 5\n")

    def test_packaging_switches_match_hybrid_build(self):
        build = " ".join((scripts / "build-studio.sh").read_text().replace("\\\n", " ").split())
        self.assertIn("python3 scripts/wasm_products.py", build)
        packager = runpy.run_path(str(scripts / "wasm_products.py"))
        for command in ("BINDGEN", "OPT"):
            self.assertEqual(profile[command], packager[command])
        self.assertIn('profile=studio-small; out=dist/hybrid; features=(--no-default-features --features hybrid)', build)


if __name__ == "__main__":
    unittest.main()
