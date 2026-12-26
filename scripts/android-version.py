"""Encode X.Y.Z in Android's positive versionCode, reserving 1 and 2 for prototypes."""
import re
import sys

if len(sys.argv) != 2 or not re.fullmatch(r"(?:0|[1-9][0-9]{0,3})(?:\.(?:0|[1-9][0-9]{0,2})){2}", sys.argv[1]):
    sys.exit("Android requires X.Y.Z with at most three digits each for Y and Z")
major, minor, patch = map(int, sys.argv[1].split("."))
code = major * 1_000_000 + minor * 1_000 + patch
if not 2 < code <= 2_100_000_000:
    sys.exit("Android version code must be between 3 and 2100000000")
print(code)
