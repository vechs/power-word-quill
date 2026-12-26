"""Verify the companion manifest without needing an SDK or phone."""

from pathlib import Path
import unittest
from xml.etree import ElementTree

ANDROID = "{http://schemas.android.com/apk/res/android}"
MANIFEST = Path(__file__).resolve().parents[2] / "platform/android/AndroidManifest.xml"


class CompanionPermissions(unittest.TestCase):
    def test_no_recording_permission_or_capture_service(self):
        manifest = ElementTree.parse(MANIFEST)
        permissions = {
            node.attrib[ANDROID + "name"]
            for node in manifest.getroot()
            if node.tag.startswith("uses-permission")
        }
        self.assertEqual(
            permissions,
            {"android.permission.INTERNET", "android.permission.CAMERA"},
        )
        for service in manifest.findall("./application/service"):
            types = service.get(ANDROID + "foregroundServiceType", "").split("|")
            self.assertNotIn("mediaProjection", types)
            self.assertNotIn("microphone", types)

    def test_camera_is_optional_for_the_reader(self):
        features = {
            node.get(ANDROID + "name"): node.get(ANDROID + "required")
            for node in ElementTree.parse(MANIFEST).findall("uses-feature")
        }
        self.assertEqual(features["android.hardware.camera"], "false")
        self.assertEqual(features["android.hardware.camera.autofocus"], "false")


if __name__ == "__main__":
    unittest.main()
