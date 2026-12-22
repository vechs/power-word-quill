"""Partition ggml's generated shader declarations without changing their bytes."""
from pathlib import Path
import sys

source, *outputs = map(Path, sys.argv[1:])
data = source.read_bytes()
marker = b"const uint64_t "
first = data.index(marker)
header = data[:first]
start = first
for i, output in enumerate(outputs, 1):
    end = len(data) if i == len(outputs) else data.index(marker, len(data) * i // len(outputs))
    if end <= start or not data[start:end].rstrip().endswith(b"};"):
        raise ValueError("Unexpected ggml shader layout")
    output.write_bytes(header + data[start:end])
    start = end
