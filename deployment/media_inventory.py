#!/usr/bin/env python3
"""Compare two sorted, offline PWQ recording inventories against an independent backup pin."""
import argparse
from contextlib import contextmanager
from hashlib import sha256
import os
import re
import stat
import sys
from uuid import UUID

UUID_KEY = rb"[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}"
DIGEST = rb"[a-f0-9]{64}"
AUDIO = re.compile(rb"audio/" + UUID_KEY + rb"/(?:0|[1-9][0-9]{0,18})-(" + DIGEST + rb")(\.part)?")
MARKER = re.compile(rb"pwq/probe/(" + UUID_KEY + rb")")
ROW = re.compile(rb"([^\t\n]+)\t(0|[1-9][0-9]{0,18})\t(" + DIGEST + rb")\n")
# A canonical recording row is under 224 bytes, even with a partial chunk suffix.
LIMIT = 256


@contextmanager
def private_input(path):
    # Opening a pipe must neither block the operator nor read from a device.
    if not stat.S_ISREG(os.lstat(path).st_mode):
        raise ValueError("Use regular files without links.")
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(fd)
        if not stat.S_ISREG(before.st_mode) or stat.S_IMODE(before.st_mode) not in (0o400, 0o600):
            raise ValueError("Use private regular files with mode 0400 or 0600.")
        yield stream, (before.st_dev, before.st_ino)
        after = os.fstat(fd)
        if (before.st_size, before.st_mtime_ns, before.st_ctime_ns) != (
                after.st_size, after.st_mtime_ns, after.st_ctime_ns):
            raise ValueError("Inputs changed during verification.")


def compare(original, restored, pin):
    """Use bounded reads and keep only the previous key and aggregate totals."""
    expected = pin.read(66)
    if not re.fullmatch(DIGEST + rb"\n", expected):
        raise ValueError("Expected an independent SHA-256 pin.")
    checksum = sha256()
    count = total = 0
    previous = b""
    marker = False
    while row := original.readline(LIMIT):
        parsed = ROW.fullmatch(row)
        if not parsed:
            raise ValueError("Invalid inventory record.")
        key, size, digest = parsed.groups()
        if key <= previous:
            raise ValueError("Expected unique keys in byte order.")
        previous = key
        if identity := MARKER.fullmatch(key):
            raw = UUID(identity[1].decode("ascii")).bytes
            if marker or size != b"16" or digest != sha256(raw).hexdigest().encode():
                raise ValueError("Expected one valid identity marker.")
            marker = True
        elif audio := AUDIO.fullmatch(key):
            # Partial files may contain only a prefix of their intended payload.
            if not audio[2] and digest != audio[1]:
                raise ValueError("A complete chunk differs from its content address.")
        else:
            raise ValueError("Unexpected inventory key.")
        if row != restored.readline(LIMIT):
            raise ValueError("Restored inventory differs from the backup.")
        checksum.update(row)
        count += 1
        total += int(size)
    if not marker or checksum.hexdigest().encode() != expected[:-1]:
        raise ValueError("Missing identity marker or untrusted original inventory.")
    if restored.read(1):
        raise ValueError("Additional data in restored inventory.")
    return count, total


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("original", help="Private sorted TSV from the frozen backup")
    parser.add_argument("restored", help="Fresh private TSV from the isolated restored bucket")
    parser.add_argument("--trusted-sha256-file", required=True,
                        help="Independently protected SHA-256 of the original TSV, lowercase with LF")
    args = parser.parse_args()
    try:
        with private_input(args.original) as (original, first), \
                private_input(args.restored) as (restored, second), \
                private_input(args.trusted_sha256_file) as (pin, third):
            if len({first, second, third}) != 3:
                raise ValueError("Supply three distinct files.")
            count, size = compare(original, restored, pin)
    except OSError:
        sys.exit("Could not safely read the inventory files.")
    except ValueError as error:
        sys.exit(str(error))
    print(f"Exact inventory match for {count} objects and {size} bytes.")


if __name__ == "__main__":
    main()
