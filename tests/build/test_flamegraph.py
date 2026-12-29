"""Check stack aggregation and XML escaping without a browser or native profiler."""
from pathlib import Path
import runpy
import unittest
from xml.etree import ElementTree

graph = runpy.run_path(str(Path(__file__).resolve().parents[2] / "scripts/render-flamegraph.py"))


class Flamegraph(unittest.TestCase):
    def test_inclusive_and_self_samples(self):
        lines = ["app;A<B>& 1", "app;A<B>& 2", "app 1", "other 2"]
        svg = ElementTree.fromstring("".join(graph["render"](lines, "<test>")))
        titles = [element.text for element in svg.findall(".//{*}title")]
        self.assertIn("<test>", titles)
        self.assertIn("app  ·  4 samples (66.67%)", titles)
        self.assertIn("A<B>&  ·  3 samples (50.00%)", titles)
        self.assertEqual(len(titles), 5)

    def test_cumulative_time(self):
        svg = "".join(graph["render"](["package;crate 30"], "Cargo", "milliseconds"))
        self.assertIn("30 Cargo unit milliseconds", svg)
        self.assertIn("crate  ·  30 ms (100.00%)", svg)

    def test_bad_input(self):
        for lines in ([], ["empty"], ["a;b -3"], ["x 0"]):
            with self.assertRaises(ValueError):
                graph["aggregate"](lines)


if __name__ == "__main__":
    unittest.main()
