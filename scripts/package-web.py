"""Pack a fresh, session-free editor for embedding in the desktop binaries."""
from filecmp import cmp
from pathlib import Path
from zipfile import ZipFile, ZipInfo
import sys

root = Path(sys.argv[1])
out = Path("dist/pwq-web.zip")


def add(archive, path):
    data = path.read_bytes()
    if path.name == "index.html":
        data = data.replace(b"<html ", b"<html data-hosted ", 1)
    # ZipInfo defaults to ZIP_STORED. The desktop serves these exact bytes.
    archive.writestr(ZipInfo(path.relative_to(root).as_posix()), data)


# Include all notices without exposing an arbitrary filesystem on the server.
with ZipFile(root / "licences.zip", "w") as archive:
    for path in [root / "LICENSE.md", *sorted((root / "licenses").rglob("*"))]:
        if path.is_file():
            add(archive, path)
with ZipFile(root / "editor.zip", "w") as archive:
    for path in sorted(root.iterdir()) + sorted((root / "locales").glob("*.json")):
        if path.is_file() and path.name != "editor.zip":
            add(archive, path)
# The desktop build script watches the archive, including its modification
# time. Preserve that timestamp only when every byte is unchanged.
editor = root / "editor.zip"
if not out.is_symlink() and out.is_file() and cmp(editor, out, shallow=False):
    editor.unlink()
else:
    editor.replace(out)
