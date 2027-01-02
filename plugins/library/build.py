"""Generate one portable catalogue. The digest pins the exact UTF-8 manifest."""
import argparse
import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def build():
    entries = json.loads((ROOT / "packages.json").read_text(encoding="utf-8"))
    for package in entries:
        manifest = json.dumps({"pages": package.pop("pages")}, ensure_ascii=False,
                              separators=(",", ":"), sort_keys=True)
        package["sha256"] = hashlib.sha256(manifest.encode("utf-8")).hexdigest()
        package["manifest"] = manifest
    return (json.dumps({"version": 1, "entries": entries}, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the checked-in catalogue")
    args = parser.parse_args()
    target = ROOT / "index.json"
    expected = build()
    if args.check:
        if target.read_bytes() != expected:
            parser.error("Stale index. Run python3 plugins/library/build.py")
    else:
        target.write_bytes(expected)
