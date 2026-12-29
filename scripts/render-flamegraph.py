#!/usr/bin/env python3
"""Render folded active-thread samples as a self-contained, script-free SVG."""
import argparse
from collections import defaultdict
from html import escape
from pathlib import Path
from zlib import crc32


class Node:
    def __init__(self):
        self.count = 0
        self.children = defaultdict(Node)


def aggregate(lines):
    root = Node()
    depth = 0
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        path, _, weight = line.rstrip().rpartition(" ")
        if not weight.isdecimal() or not path or int(weight) <= 0:
            raise ValueError(f"Invalid stack on line {number}")
        frames = path.split(";")
        depth = max(depth, len(frames))
        node = root
        node.count += int(weight)
        for frame in frames:
            node = node.children[frame]
            node.count += int(weight)
    if not root.count:
        raise ValueError("No samples")
    return root, depth


def render(lines, title, unit="samples"):
    timing = unit == "milliseconds"
    scale = "Cargo unit milliseconds" if timing else "active thread samples"
    suffix = "ms" if timing else "samples"
    root, depth = aggregate(lines)
    width, step = 1720, 20
    height = 118 + step * (depth + 1)
    yield f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">'
    yield f'<title>{escape(title)}</title>'
    yield '<style>text{font:12px monospace;fill:#2b1824}g:hover rect{fill:#88e2d3}g text{pointer-events:none}</style>'
    yield '<rect width="100%" height="100%" fill="#241924"/>'
    yield f'<text x="24" y="36" style="font:bold 24px sans-serif;fill:#ffe3a0">{escape(title)}</text>'
    yield (f'<text x="24" y="64" style="fill:#fff4e1">{root.count:,} {scale}'
           '   ·   Width shows inclusive share   ·   Read bottom up   ·   Hover for full symbols</text>')
    pixels = (width - 48) / root.count
    pending = [("Cargo unit milliseconds" if timing else "All active samples", root, 0, 0)]
    while pending:
        name, node, offset, level = pending.pop()
        x, y = offset * pixels + 24, height - 24 - (level + 1) * step
        size = node.count * pixels
        colour = 12 + crc32(name.encode()) % 35
        label = escape(f"{name}  ·  {node.count:,} {suffix} ({node.count/root.count:.2%})")
        yield (f'<g><title>{label}</title><rect x="{x:.3f}" y="{y}" width="{size:.3f}" height="19"'
               f' fill="hsl({colour},90%,70%)" stroke="#241924" stroke-width="0.35"/>')
        budget = int((size - 10) / 7.5)
        if budget >= 4:
            short = name if len(name) <= budget else name[:budget-1] + "…"
            yield f'<text x="{x+4:.3f}" y="{y+14}">{escape(short)}</text>'
        yield '</g>'
        # Leave self samples as empty space above the frame.
        for child, branch in sorted(node.children.items(), key=lambda item: (-item[1].count, item[0])):
            pending.append((child, branch, offset, level + 1))
            offset += branch.count
    yield '</svg>'


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folded", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--title", default="Power Word Quill · Active thread samples")
    parser.add_argument("--unit", choices=("samples", "milliseconds"), default="samples")
    args = parser.parse_args()
    with args.folded.open(encoding="utf-8") as source:
        svg = "\n".join(render(source, args.title, args.unit))
    args.output.write_text(svg + "\n", encoding="utf-8")
