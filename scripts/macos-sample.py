#!/usr/bin/env python3
"""Convert macOS sample call trees into folded flame graph stacks.

Samples include sleeping threads. Drop common blocking leaves by default.
Remaining samples approximate active work and are not scheduler CPU counters.
"""
import argparse
from collections import Counter
from pathlib import Path
import re
import subprocess

FRAME = re.compile(r"^([ +!|:.]+)(\d+) (.+)$")
WAIT = re.compile(
    r"^_*(mach_msg|psynch_|ulock_wait|semwait_|semaphore_|kevent|select|poll|workq_kernreturn|"
    r"wait4|waitid|pthread_cond_wait|sigwait|nanosleep|sleep|thread_switch|read$|recvfrom|recvmsg)"
)


def stack_key(frames):
    # Accelerate can return hundreds of identical unsymbolicated BLAS frames.
    # Preserve their weight and image without drawing a fictitious 512-deep tower.
    key = []
    for name in frames:
        if name.endswith(" (unknown symbol)") and key and name == key[-1]:
            continue
        key.append(name)
    return ";".join(key)


def fold(lines, keep_waits=False):
    stacks = Counter()
    path = []
    skipped = 0

    def close():
        nonlocal skipped
        _, count, name = path.pop()
        if count <= 0 or name == "thread":
            return
        if not keep_waits and WAIT.match(name):
            skipped += count
            return
        key = stack_key([n for _, _, n in path if n != "thread"] + [name])
        stacks[key] += count

    lines = iter(lines)
    for line in lines:
        if line.startswith("Call graph:"):
            break
    else:
        raise ValueError("Missing sample call graph")
    for line in lines:
        if line.startswith(("Total number", "Sort by top", "Binary Images:")):
            break
        match = FRAME.match(line)
        if not match:
            continue
        indent, weight, label = match.groups()
        depth, count = len(indent), int(weight)
        name, _, image = label.partition("  (in ")
        if name.startswith("Thread_"):
            name = "thread"
        elif name == "???":
            name = image.partition(")")[0] + " (unknown symbol)"
        name = name.replace(";", ",")
        while path and path[-1][0] >= depth:
            close()
        if path:
            path[-1][1] -= count
        path.append([depth, count, name])
    while path:
        close()
    return stacks, skipped


def convert(source, destination, keep_waits=False):
    with source.open(errors="replace") as data:
        stacks, skipped = fold(data, keep_waits)
    if not stacks:
        raise ValueError("No active samples found")
    demangler = Path("/usr/bin/c++filt")
    symbols = sorted({name for key in stacks for name in key.split(";")
                      if name.startswith(("_R", "_ZN"))})
    names = {}
    if symbols and demangler.exists():
        result = subprocess.run([demangler], input="\n".join(symbols) + "\n",
                                text=True, capture_output=True, check=True)
        decoded = result.stdout.splitlines()
        if len(decoded) == len(symbols):
            names = dict(zip(symbols, decoded))
    with destination.open("w") as output:
        for path, weight in sorted(stacks.items()):
            label = ";".join(names.get(name, name).replace(";", ",") for name in path.split(";"))
            print(label, weight, file=output)
    print(f"{sum(stacks.values())} thread samples retained, {skipped} blocking samples excluded")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sample", type=Path)
    parser.add_argument("folded", type=Path)
    parser.add_argument("--keep-waits", action="store_true")
    args = parser.parse_args()
    convert(args.sample, args.folded, args.keep_waits)
