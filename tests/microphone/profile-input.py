#!/usr/bin/env python3
"""Test double for the macOS media helper, installed only beside a disposable benchmark binary."""
from pathlib import Path
import os
import sys
import time

root = Path(os.environ["CALL_NOTES_PREVIEW_HOME"])
if Path(__file__).parent != root or not (root / "synthetic-fixture").is_file():
    sys.exit("Missing synthetic recording fixture")
if sys.argv[1] == "permissions":
    print('{"microphone": true}')
elif sys.argv[1] == "mic":
    # Match the capture worker’s 20 ms, 16 kHz mono f32le input.
    data = (root / "synthetic.pcm").read_bytes()
    start = time.monotonic()
    for frame, offset in enumerate(range(0, len(data), 1280)):
        time.sleep(max(0, start + frame * 0.020 - time.monotonic()))
        sys.stdout.buffer.write(data[offset:offset + 1280].ljust(1280, b"\0"))
        sys.stdout.buffer.flush()
    (root / "complete").touch()
    # Stay alive until Recording::stop tears down the capture child.
    time.sleep(30)
else:
    sys.exit("Unsupported synthetic helper request")
