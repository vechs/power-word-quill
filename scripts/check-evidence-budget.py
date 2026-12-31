"""Check token budgets on synthetic Assistant and MCP evidence. No model calls."""
import os
import re
import subprocess

import tiktoken


def measure():
    result = subprocess.run(
        [
            "cargo", "test", "--locked", "-p", "quill_core", "--lib", "compact_",
            "--", "--nocapture", "--test-threads=1",
        ],
        env=dict(os.environ, PWQ_MEASURE_SYNTHETIC_ASK="1", PWQ_MEASURE_SYNTHETIC_DIALOGUE="1"),
        check=True,
        stdout=subprocess.PIPE,
        text=True,
    )
    # Single-threaded libtest may prefix a fixture's first line with the test name.
    marker = r"(PWQ_(?:SYNTHETIC|MCP)_(?:RAW|COMPACT)) (.+)"
    pages = dict(re.findall(marker, result.stdout))
    if len(pages) != 4:
        raise SystemExit("Missing evidence measurement. Check synthetic fixture output.")
    return pages


def main():
    pages = measure()
    encodings = [tiktoken.get_encoding(name) for name in ("o200k_base", "cl100k_base")]
    for fixture in ("SYNTHETIC", "MCP"):
        raw, compact = (pages[f"PWQ_{fixture}_{part}"] for part in ("RAW", "COMPACT"))
        print(f"{fixture} JSON bytes {len(raw.encode())} -> {len(compact.encode())}")
        for encoding in encodings:
            before, after = (len(encoding.encode(s)) for s in (raw, compact))
            print(f"{fixture} {encoding.name} tokens {before} -> {after}")
            if not 0 < 2 * after < before:
                raise SystemExit("Expected compact evidence below half of the full token count")


if __name__ == "__main__":
    main()
