"""Check package versions, or stamp a release tag into a disposable CI checkout."""
import argparse
from pathlib import Path
import plistlib
import re

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("expected", nargs="?", help="require this exact version")
parser.add_argument("--stamp", metavar="VERSION", help="rewrite package metadata for a release")
args = parser.parse_args()
if args.stamp is not None and args.expected is not None:
    parser.error("choose either a version check or --stamp")


def validate(version):
    # Cargo requires canonical semver and the Windows fields are 16-bit words.
    word = r"(?:0|[1-9][0-9]{0,4})"
    if not re.fullmatch(rf"{word}\.{word}\.{word}", version):
        parser.error(f"expected a numeric X.Y.Z version, got {version!r}")
    if any(int(word) > 65535 for word in version.split(".")):
        parser.error("Windows version fields cannot exceed 65535")
    return version


# Locate only the project packages. A dependency can share our version.
# Apple's Command Line Tools can ship a Python older than tomllib.
updates = {}


def field(file, pattern, old, new):
    path = root / file
    if path not in updates:
        updates[path] = path.read_text(encoding="utf-8")
    text = updates[path]
    matches = list(re.finditer(pattern, text, re.M))
    if len(matches) != 1 or matches[0][1] != old:
        raise SystemExit(f"{file}: expected one {pattern} with value {old!r}")
    start, end = matches[0].span(1)
    updates[path] = text[:start] + new + text[end:]


manifest = r'^\[workspace\.package\]\s+version = "([^"]+)"$'
match = re.search(manifest, (root / "Cargo.toml").read_text(encoding="utf-8"), re.M)
if not match:
    raise SystemExit("Missing package version in Cargo.toml")
current = validate(match[1])
version = validate(args.stamp) if args.stamp is not None else current
if args.expected is not None and current != args.expected:
    parser.error(f"expected {args.expected}, found {current}")

field("Cargo.toml", manifest, current, version)
for name in (
    "power-word-quill", "quill_core", "quill_design", "quill_gallery",
    "quill_plugin_library", "quill_portal", "quill_studio", "quill_sync", "quill_ui", "quill_views", "quill_web",
):
    field("Cargo.lock", rf'^name = "{name}"\nversion = "([^"]+)"$', current, version)

# Android locks the shared path dependencies at the workspace version.
for name in ("quill_design", "quill_plugin_library", "quill_portal", "quill_sync", "quill_ui"):
    field("crates/quill_mobile/Cargo.lock", rf'^name = "{name}"\nversion = "([^"]+)"$', current, version)
plist = "platform/macos/Info.plist"
field(plist, r"<key>CFBundleShortVersionString</key>\s*<string>([^<]+)</string>", current, version)
if plistlib.loads(updates[root / plist].encode())["CFBundleShortVersionString"] != version:
    parser.error("unexpected macOS bundle version")

rc = "platform/windows/windows.rc"
for key in ("FILEVERSION", "PRODUCTVERSION"):
    field(
        rc, rf"^{key} (.+)$",
        current.replace(".", ",") + ",0", version.replace(".", ",") + ",0",
    )
for key in ("ProductVersion", "FileVersion"):
    field(rc, rf'VALUE "{key}", "([^"]+)"', current, version)

# Validate every field before changing any file. Normal builds stay read-only.
if version != current:
    for path, text in updates.items():
        path.write_text(text, encoding="utf-8")
print(version)
