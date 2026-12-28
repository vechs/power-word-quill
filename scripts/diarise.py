#!/usr/bin/env python3
"""Optional PWQ worker adapter for a local pyannote Community-1 pipeline."""

import json
import os
from pathlib import Path
import sys


def anonymous_turns(diarisation):
    ids = {}
    turns = []
    for turn, speaker in diarisation:
        start = max(0, round(turn.start * 1000))
        end = round(turn.end * 1000)
        if start < end:
            number = ids.setdefault(speaker, len(ids) + 1)
            if number > 64 or len(turns) >= 65536:
                raise ValueError("Diarisation exceeds supported limits")
            turns.append(dict(start_ms=start, end_ms=end, speaker_number=number))
    turns.sort(key=lambda turn: turn["start_ms"])
    return turns


def main(wave, destination):
    # Do not download weights at runtime or send pipeline usage metrics.
    os.environ.update(HF_HUB_OFFLINE="1", PYANNOTE_METRICS_ENABLED="0",
                      HF_HUB_DISABLE_TELEMETRY="1", HOME=str(destination.parent))
    from pyannote.audio import Pipeline

    model = Path(__file__).resolve().with_name("community-1")
    if not model.is_dir():
        raise FileNotFoundError("Install Community-1 beside this adapter")
    pipeline = Pipeline.from_pretrained(str(model))
    turns = anonymous_turns(pipeline(wave).speaker_diarization)
    destination.write_text(json.dumps(turns, separators=(",", ":")), encoding="utf-8")


if __name__ == "__main__":
    main(sys.argv[1], Path(sys.argv[2]))
