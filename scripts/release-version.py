"""Check the desktop version before building or publishing a release."""
from pathlib import Path
import plistlib
import re
import sys

root = Path(__file__).resolve().parents[1]


def check(path, value, expected):
    if value != expected:
        raise SystemExit(f"{path} has {value!r}, expected {expected!r}")


def cargo_version(crate):
    # Apple's Command Line Tools can ship a Python older than tomllib.
    path = root / crate / "Cargo.toml"
    package = path.read_text().split("[package]", 1)[1].split("[", 1)[0]
    match = re.search(r'^version\s*=\s*"(\d+\.\d+\.\d+)"', package, re.M)
    if not match:
        raise SystemExit(f"Expected a release version in {path}")
    return match[1]


version = cargo_version("Desktop")
check("Backend/Cargo.toml (MCP)", cargo_version("Backend"), version)
info = plistlib.loads((root / "Native/Info.plist").read_bytes())
check("Native/Info.plist", info["CFBundleShortVersionString"], version)
resource = (root / "Desktop/assets/windows.rc").read_text()
for key in ("FILEVERSION", "PRODUCTVERSION"):
    check(key, re.findall(rf"^{key} (.+)$", resource, re.M), [version.replace(".", ",") + ",0"])
for key in ("ProductVersion", "FileVersion"):
    check(key, re.findall(rf'VALUE "{key}", "([^"]+)"', resource), [version])
if len(sys.argv) > 1:
    check("Git tag", sys.argv[1], version)
print(version)
