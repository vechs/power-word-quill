"""Check how the editor archive invalidates desktop builds."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

SCRIPT = Path(__file__).resolve().parents[2] / "scripts/package-web.py"


class EditorArchive(unittest.TestCase):
    def test_only_changed_bytes_replace_the_watched_archive(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            editor = root / "dist/input"
            editor.mkdir(parents=True)
            (editor / "LICENSE.md").write_text("Sample")
            index = editor / "index.html"
            index.write_text('<html lang="en">One</html>')
            archive = root / "dist/pwq-web.zip"

            def pack():
                subprocess.run([sys.executable, SCRIPT, editor], cwd=root, check=True)
                self.assertFalse((editor / "editor.zip").exists())

            pack()
            # Use a fixed old timestamp so this also works with coarse filesystems.
            old = 1_600_000_000
            os.utime(archive, (old, old))
            pack()
            self.assertEqual(archive.stat().st_mtime, old)
            index.write_text('<html lang="en">Two</html>')
            pack()
            self.assertNotEqual(archive.stat().st_mtime, old)
            with ZipFile(archive) as bundle:
                self.assertEqual(bundle.read("index.html"), b'<html data-hosted lang="en">Two</html>')


if __name__ == "__main__":
    unittest.main()
