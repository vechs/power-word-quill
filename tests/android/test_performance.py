"""No device attached. Use only synthetic Android diagnostic output."""
import json
import unittest
import performance as perf

LAYER = f"SurfaceView[{perf.PACKAGE}/demo](BLAST)#4"


class Measurements(unittest.TestCase):
    def test_ambiguous_layers_and_missing_stats_are_unavailable(self):
        self.assertIsNone(perf.surface(LAYER + "\n" + LAYER + "2"))
        self.assertIsNone(perf.surface("SurfaceView[unrelated/app]"))
        self.assertIsNone(perf.memory_kib("No access"))
        self.assertEqual(perf.frames("Access denied"), (None, []))
        self.assertIsNone(perf.percentile([], 95))

    def test_native_activity_and_android_15_names(self):
        activity = f"{perf.PACKAGE}/dev.gpui.mobile.QuillActivity#101"
        output = "\n".join((
            f"RequestedLayerState{{{activity} parentId=100}}",
            f"RequestedLayerState{{3861d7f {activity} parentId=93}}",
            f"RequestedLayerState{{Surface(name={activity})#104}}",
            f"RequestedLayerState{{ActivityRecord{{{activity} parentId=92}}",
            f"SurfaceView[other.{perf.PACKAGE}/demo](BLAST)#3",
        ))
        self.assertEqual(perf.surface(output), activity)
        self.assertEqual(perf.surface(activity), activity)
        self.assertIsNone(perf.surface(output + "\n" + activity + "2"))
        self.assertEqual(perf.surface(output + f"\nRequestedLayerState{{{LAYER}}}"), LAYER)
        self.assertEqual(perf.frames("16666666\n"), (None, []))
        self.assertEqual(perf.frames("16666666\n0 0 0"), (16666666, []))

    def test_typing_requires_an_unambiguous_dialog_and_tracks_only_its_buffer(self):
        activity = f"{perf.PACKAGE}/dev.gpui.mobile.QuillActivity#1"
        dialog = activity + "2"
        layers = activity

        def shell(*cmd):
            if cmd[0] == "pidof":
                return "123"
            if cmd[1] == "meminfo":
                return ""
            if cmd[-1] == "--list":
                return layers
            self.assertEqual(cmd[-1], dialog)
            return "16666666\n0 0 0"

        def open_editor(seconds):
            nonlocal layers
            if seconds == 6:
                layers += "\n" + dialog

        with self.assertRaisesRegex(RuntimeError, "Expected one PWQ"):
            perf.measure(shell, "typing", 2, lambda _: None)
        result = perf.measure(shell, "typing", 2, open_editor)
        self.assertEqual(result["presentation_count"], 0)
        with self.assertRaisesRegex(RuntimeError, "single PWQ"):
            perf.measure(shell, "typing", 2, open_editor)

    def test_only_new_presentations_and_no_identifiers(self):
        snapshots = iter([100, 120, 120, 160, 200])

        def shell(*cmd):
            if cmd[0] == "pidof":
                return "1234"
            if cmd[1] == "meminfo":
                return "TOTAL PSS: 1234 TOTAL RSS: 5678"
            if cmd[-1] == "--list":
                return "SurfaceView[another/app]\n" + LAYER
            self.assertEqual(cmd[-1], LAYER)
            t = next(snapshots) * 1_000_000
            return f"16666667\n0 0 0\n12 {perf.PENDING} 12\n7 {t} 3"

        results = perf.measure(shell, "scroll", 2, lambda _: None)
        self.assertEqual(results["pss_after_kib"], 1234)
        self.assertEqual(results["presentation_count"], 3)
        self.assertEqual(results["interval_p95_ms"], 40)
        self.assertNotIn(perf.PACKAGE, json.dumps(results))
