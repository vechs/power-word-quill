"""Pack a fresh, session-free editor for embedding in the desktop binaries."""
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
(root / "editor.zip").replace(out)
