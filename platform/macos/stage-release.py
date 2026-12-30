"""Reconstruct only the expected files from the tested macOS build artifact."""

import hashlib
from pathlib import Path
import plistlib
import shutil
import stat
import sys
import zipfile

ARCHIVE = "power-word-quill-macos-arm64.zip"
BUNDLE = "Power Word Quill.app"
BINARIES = {
    "MacOS/PowerWordQuill",
    "MacOS/power-word-quill-media",
    "MacOS/ffmpeg",
    "MacOS/ffprobe",
    "Frameworks/libCallWhisper.dylib",
}


def stage(incoming, output, version, *, final=False):
    archive = incoming / ARCHIVE
    if archive.stat().st_size > 1024**3:
        raise ValueError("Mac archive exceeds updater limit")
    digest = hashlib.sha256()
    with archive.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    if (incoming / (ARCHIVE + ".sha256")).read_bytes() != f"{digest.hexdigest()}  {ARCHIVE}\n".encode():
        raise ValueError("Mac archive checksum mismatch")

    output.mkdir(mode=0o700)
    contents = output / BUNDLE / "Contents"
    required = BINARIES | {"Info.plist", "_CodeSignature/CodeResources"}
    prefix = f"{BUNDLE}/Contents/"
    with zipfile.ZipFile(archive) as source:
        if len(source.filelist) > 20000 or sum(i.file_size for i in source.filelist) > 4 * 1024**3:
            raise ValueError("Unexpected Mac archive size")
        for item in source.infolist():
            if not final and item.filename.startswith("__MACOSX/"):
                continue  # Never restore metadata. Reject it in the updater package.
            parts = item.filename.removesuffix("/").split("/")
            if (parts[0] != BUNDLE or ":" in item.filename or "\\" in item.filename
                    or any(part in ("", ".", "..") for part in parts)):
                raise ValueError("Unexpected Mac archive path")
            if item.is_dir():
                continue
            name = item.filename.removeprefix(prefix)
            if (not item.filename.startswith(prefix) or not stat.S_ISREG(item.external_attr >> 16)
                    or not (name in required or name.startswith("Resources/")
                            or (final and name == "CodeResources"))):
                raise ValueError("Unexpected Mac archive entry")
            if final and name in BINARIES and not item.external_attr >> 16 & 0o111:
                raise ValueError("Missing Mac executable bit")
            dest = contents / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            with source.open(item) as src, dest.open("xb") as dst:
                shutil.copyfileobj(src, dst)
            dest.chmod(0o755 if name in BINARIES else 0o644)
            required.discard(name)
    if required:
        raise ValueError("Incomplete Mac application")
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if (info.get("CFBundleIdentifier") != "local.powerwordquill"
            or info.get("CFBundleExecutable") != "PowerWordQuill"
            or info.get("CFBundleShortVersionString") != version):
        raise ValueError("Mac identity or version mismatch")


if __name__ == "__main__":
    stage(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], final=sys.argv[4:] == ["--final"])
