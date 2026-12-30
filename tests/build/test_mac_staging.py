"""Mac release staging rejects mislabelled or unsafe artifacts without a signing identity."""

import hashlib
from pathlib import Path
import plistlib
import runpy
import stat
import tempfile
import unittest
import zipfile

signer = runpy.run_path("platform/macos/stage-release.py")
BUNDLE = signer["BUNDLE"]
ARCHIVE = signer["ARCHIVE"]


class MacRelease(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.stage = self.root / "stage"

    def fixture(self, extra=None, mode=stat.S_IFREG):
        with zipfile.ZipFile(self.root / ARCHIVE, "w") as archive:
            prefix = f"{BUNDLE}/Contents/"
            info = {
                "CFBundleExecutable": "PowerWordQuill", "CFBundleIdentifier": "local.powerwordquill",
                "CFBundleShortVersionString": "1.2.3",
            }
            for name in signer["BINARIES"] | {"_CodeSignature/CodeResources", "Info.plist", "Resources/File"}:
                item = zipfile.ZipInfo(prefix + name)
                item.external_attr = (stat.S_IFREG | (0o755 if name in signer["BINARIES"] else 0o644)) << 16
                archive.writestr(item, plistlib.dumps(info) if name == "Info.plist" else b"test")
            if extra:
                item = zipfile.ZipInfo(prefix + extra)
                item.external_attr = mode << 16
                archive.writestr(item, b"target")
        digest = hashlib.sha256((self.root / ARCHIVE).read_bytes()).hexdigest()
        (self.root / (ARCHIVE + ".sha256")).write_text(f"{digest}  {ARCHIVE}\n")

    def test_fresh_stage_and_binary_modes(self):
        self.fixture()
        signer["stage"](self.root, self.stage, "1.2.3")
        files = self.stage / BUNDLE / "Contents"
        self.assertTrue((files / "MacOS/PowerWordQuill").stat().st_mode & 0o111)
        self.assertFalse((files / "Resources/File").stat().st_mode & 0o111)
        with self.assertRaises(FileExistsError):
            signer["stage"](self.root, self.stage, "1.2.3")

    def test_updater_package_forbids_macos_metadata(self):
        self.fixture()
        with zipfile.ZipFile(self.root / ARCHIVE, "a") as archive:
            archive.writestr("__MACOSX/extra", b"metadata")
        digest = hashlib.sha256((self.root / ARCHIVE).read_bytes()).hexdigest()
        (self.root / (ARCHIVE + ".sha256")).write_text(f"{digest}  {ARCHIVE}\n")
        with self.assertRaisesRegex(ValueError, "archive path"):
            signer["stage"](self.root, self.stage, "1.2.3", final=True)

    def test_bad_inputs(self):
        for index, (name, mode) in enumerate([
            ("Resources/../../escape", stat.S_IFREG), ("Resources/link", stat.S_IFLNK),
            ("MacOS/extra", stat.S_IFREG),
        ]):
            self.fixture(name, mode)
            with self.assertRaises(ValueError):
                signer["stage"](self.root, self.root / str(index), "1.2.3")
        self.fixture()
        with self.assertRaises(ValueError):
            signer["stage"](self.root, self.stage, "3.2.1")
        (self.root / ARCHIVE).write_bytes(b"bad checksum")
        with self.assertRaisesRegex(ValueError, "checksum"):
            signer["stage"](self.root, self.root / "other", "1.2.3")


if __name__ == "__main__":
    unittest.main()
