"""Exercise the offline operator tool without reading any bucket or credential."""
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from uuid import uuid4

TOOL = Path(__file__).resolve().parents[2] / "deployment" / "media_inventory.py"


def inventory(objects):
    """Convert only the synthetic in-memory bucket to canonical rows."""
    for path, data in sorted(objects.items()):
        key = path.split("/", 2)[2]
        yield f"{key}\t{len(data)}\t{sha256(data).hexdigest()}\n".encode("ascii")


def write(path, records):
    path.touch(mode=0o600)
    with path.open("wb") as stream:
        stream.writelines(records)


def seal(root, records):
    """Pin original rows once, before the simulated loss of the primary."""
    digest = sha256()
    original = root / "original.tsv"
    original.touch(mode=0o600)
    with original.open("wb") as stream:
        for row in records:
            digest.update(row)
            stream.write(row)
    write(root / "pin", [digest.hexdigest().encode() + b"\n"])


def verify(root, rows=None, *, success=False):
    candidate = root / "candidate.tsv"
    if rows is not None:
        write(candidate, rows)
    result = subprocess.run([sys.executable, "-I", TOOL, root / "original.tsv", candidate,
                             "--trusted-sha256-file", root / "pin"],
                            capture_output=True, text=True, timeout=30)
    if success:
        assert result.returncode == 0 and "Exact inventory match" in result.stdout, result.stderr
        return result.stdout
    assert result.returncode == 1 and not result.stdout and result.stderr
    assert all(text not in result.stderr for text in ["Traceback", "audio/", "pwq/probe/",
                                                      str(root), "candidate.tsv"])


def test(root):
    identity = uuid4()
    chunk = b"synthetic"
    name = f"/bucket/audio/{uuid4()}/0-{sha256(chunk).hexdigest()}"
    audio, part, marker = inventory({
        name: chunk, name + ".part": chunk[:2], f"/bucket/pwq/probe/{identity}": identity.bytes,
    })
    rows = [audio, part, marker]
    seal(root, rows)
    assert "3 objects and 27 bytes" in verify(root, rows, success=True)
    for wrong in [rows[:-1], rows + [marker], [part, marker], [audio, marker],
                  [audio, part, marker[:-1]], [audio, part, b"x" * 4096]]:
        verify(root, wrong)

    # Supplying two identically wrong files must not bypass structural checks
    # or the separate pin. Include a valid, but different, historical pair.
    write(root / "original.tsv", [marker])
    verify(root, [marker])
    for invalid in [[], [audio], [audio, audio, marker], [part, audio, marker],
                    [audio, marker, marker], [marker.replace(b"\t16\t", b"\t15\t")],
                    [marker.replace(b"\t16\t", b"\t016\t")], [marker.rstrip()],
                    [b"x" * 257, marker], [audio.replace(b"audio/", b"../"), marker],
                    [audio[:-65] + b"0" * 64 + b"\n", marker]]:
        seal(root, invalid)
        verify(root, invalid)
    seal(root, [marker])
    verify(root, [marker], success=True)
    candidate = root / "candidate.tsv"
    candidate.chmod(0o644)
    verify(root)
    candidate.unlink()
    candidate.symlink_to(root / "original.tsv")
    verify(root)
    candidate.unlink()
    os.link(root / "original.tsv", candidate)
    verify(root)
    candidate.unlink()
    os.mkfifo(candidate)
    verify(root)
    candidate.unlink()
    write(root / "pin", [b"0" * 64 + b"\nextra"])
    verify(root, [marker])


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this rehearsal with Python assertions enabled")
    with tempfile.TemporaryDirectory() as folder:
        test(Path(folder))
    print("Verified exact sorted inventories, independent pins, private inputs and redacted errors.")
