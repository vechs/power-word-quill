"""Compare speaking starts, stops and attribution on one monotonic capture clock.

No Discord connection, SDK, screen capture or audio. Each anonymous speaker slot
represents the same participant in all three streams for the duration of a trial.
"""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import statistics

HEADER = "ms,generation,source,slot,active"
SOURCES = ("truth", "rings", "callbacks")
MAX_ROWS = 100_000

# Known speech overlaps, hidden tile, callback lost at reconnect and a stale
# stop from the previous subscription. Times are invented for the test.
SYNTHETIC = """ms,generation,source,slot,active
100,1,phrase,0,1
100,1,truth,1,1
125,1,callbacks,1,1
210,1,rings,1,1
310,1,truth,2,1
335,1,callbacks,2,1
450,1,rings,2,1
500,1,truth,2,0
540,1,callbacks,2,0
580,1,rings,2,0
700,1,truth,1,0
700,1,phrase,0,0
800,1,rings,1,0
900,2,reset,0,0
1000,2,phrase,0,1
1000,2,truth,2,1
1050,2,callbacks,2,1
1100,1,callbacks,2,0
1200,2,rings,0,1
1350,2,truth,2,0
1350,2,phrase,0,0
1380,2,callbacks,2,0
1400,2,rings,0,0
1500,2,end,0,0
"""


def rows(file):
    if file.readline(80).strip() != HEADER:
        raise ValueError("Unexpected columns")
    for _ in range(MAX_ROWS):
        line = file.readline(80)
        if not line:
            return
        fields = line.strip().split(",")
        if len(line) >= 80 or len(fields) != 5:
            raise ValueError("Expected five fields")
        ms, generation, source, slot, active = fields
        if not all(v.isascii() and v.isdecimal() and len(v) <= 8
                   for v in (ms, generation, slot, active)):
            raise ValueError("Expected anonymous numeric fields")
        yield int(ms), int(generation), source, int(slot), int(active)
    if file.read(1):
        raise ValueError("Split long traces into separate trials")


def dominant(durations):
    ranked = durations.most_common(2)
    if not ranked or (len(ranked) == 2 and ranked[0][1] == ranked[1][1]):
        return None
    return ranked[0][0]


def analyse(file):
    # Attribute elapsed time before each transition so simultaneous edges have
    # no ordering bias. No interpolation through a generation change.
    active = {s: {} for s in SOURCES}
    spans = {s: defaultdict(list) for s in SOURCES}
    counts = {s: Counter() for s in SOURCES}
    stale = Counter()
    open_signals = Counter()
    duplicates = Counter()
    phrases = []
    in_phrase = ended = False
    generation, previous = 1, 0
    for ms, epoch, source, slot, on in rows(file):
        if (ended or not previous <= ms <= 3_600_000 or not 0 < epoch <= MAX_ROWS
                or slot > 16 or on > 1 or source not in (*SOURCES, "phrase", "reset", "end")):
            raise ValueError("Invalid trace order, duration, slot or signal")
        if in_phrase and ms > previous:
            for stream in SOURCES:
                for who in active[stream]:
                    counts[stream][who] += ms - previous
        previous = ms
        if source in ("reset", "end"):
            if (slot or on or in_phrase or active["truth"]
                    or epoch != generation + int(source == "reset")):
                raise ValueError("Close reference speech and phrases before reset or end")
            for stream in SOURCES[1:]:
                for who, start in active[stream].items():
                    spans[stream][who].append((start, ms))
                    open_signals[stream] += 1
                active[stream].clear()
            generation = epoch
            ended = source == "end"
        elif epoch != generation:
            if epoch > generation or source not in SOURCES[1:]:
                raise ValueError("Unexpected subscription generation")
            stale[source] += 1
        elif source == "phrase":
            if slot or in_phrase == bool(on):
                raise ValueError("Invalid phrase boundary")
            in_phrase = bool(on)
            if not in_phrase:
                if not counts["truth"]:
                    raise ValueError("Phrase has no reference speech")
                phrases.append({s: dominant(c) for s, c in counts.items()})
                for c in counts.values():
                    c.clear()
        elif source == "truth" and slot == 0:
            raise ValueError("Reference speech needs a known speaker")
        elif (slot in active[source]) == bool(on):
            if source == "truth":
                raise ValueError("Duplicate reference transition")
            duplicates[source] += 1
        elif on:
            active[source][slot] = ms
        else:
            start = active[source].pop(slot)
            if source == "truth" and start == ms:
                raise ValueError("Empty reference interval")
            spans[source][slot].append((start, ms))

    if not ended or not phrases:
        raise ValueError("Expected a complete trace with at least one phrase")
    report = {"phrases": len(phrases), "tied_reference": sum(p["truth"] is None for p in phrases)}
    for source in SOURCES[1:]:
        measured = spans[source]
        # Pair each nonempty observation with at most one overlapping reference
        # of that speaker. A stuck indicator cannot match multiple utterances.
        lags = []
        for who, reference in spans["truth"].items():
            observed = iter((a, b) for a, b in measured[who] if a < b)
            signal = next(observed, None)
            for start, end in reference:
                while signal and signal[1] <= start:
                    signal = next(observed, None)
                if signal and signal[0] < end:
                    lags.append(signal[0] - start)
                    signal = next(observed, None)
        lags.sort()
        known = [p for p in phrases if p["truth"] is not None]
        report[source] = {
            "matched_starts": len(lags),
            "missing_starts": sum(map(len, spans["truth"].values())) - len(lags),
            "unmatched_starts": sum(map(len, measured.values())) - len(lags),
            "median_start_lag_ms": statistics.median(lags) if lags else None,
            "p95_start_lag_ms": lags[(95 * len(lags) - 1) // 100] if lags else None,
            "open_at_reset_or_end": open_signals[source],
            "stale_events": stale[source],
            "duplicate_or_unpaired_events": duplicates[source],
            "unknown_or_tied": sum(not p[source] for p in known),
            "wrong_dominant": sum(bool(p[source]) and p[source] != p["truth"] for p in known),
        }
    return report


def self_test():
    from io import StringIO
    report = analyse(StringIO(SYNTHETIC))
    rings, callbacks = report["rings"], report["callbacks"]
    assert report["phrases"] == 2 and not report["tied_reference"]
    assert rings["unknown_or_tied"] == rings["missing_starts"] == rings["unmatched_starts"] == 1
    assert rings["median_start_lag_ms"] == 125 and rings["p95_start_lag_ms"] == 140
    assert callbacks["matched_starts"] == 3
    assert callbacks["median_start_lag_ms"] == 25 and callbacks["p95_start_lag_ms"] == 50
    assert callbacks["open_at_reset_or_end"] == callbacks["stale_events"] == 1
    wrong = analyse(StringIO(SYNTHETIC.replace("rings,0,", "rings,1,")))
    assert wrong["rings"]["wrong_dominant"] == 1
    silent = analyse(StringIO("\n".join(r for r in SYNTHETIC.splitlines() if ",rings," not in r)))
    assert silent["rings"]["p95_start_lag_ms"] is None
    assert silent["rings"]["missing_starts"] == 3
    sticky = analyse(StringIO("""ms,generation,source,slot,active
10,1,callbacks,1,1
12,1,callbacks,1,1
20,1,phrase,0,1
20,1,truth,1,1
50,1,truth,1,0
80,1,truth,1,1
90,1,truth,1,0
90,1,phrase,0,0
100,1,end,0,0
"""))["callbacks"]
    assert sticky["median_start_lag_ms"] == -10
    assert sticky["matched_starts"] == sticky["missing_starts"] == 1
    assert sticky["duplicate_or_unpaired_events"] == sticky["open_at_reset_or_end"] == 1
    for bad in ["", SYNTHETIC[:-20], SYNTHETIC.replace("truth,1", "truth,123456789012345678"),
                SYNTHETIC.replace("125,1", "85,1"), SYNTHETIC.replace("2,reset", "1,reset"),
                SYNTHETIC.replace(",rings,", ",name,"), SYNTHETIC + "1510,2,end,0,0"]:
        try:
            analyse(StringIO(bad))
        except ValueError:
            continue
        raise AssertionError("Invalid trace accepted")


def main():
    from io import StringIO
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--trace", type=Path)
    mode.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        print("Offline attribution checks passed")
        return
    try:
        if args.trace:
            with args.trace.open(encoding="ascii") as file:
                report = analyse(file)
            report["source"] = "supplied timing metadata"
        else:
            report = analyse(StringIO(SYNTHETIC))
            report["source"] = "synthetic only, no SDK or screen"
    except (ValueError, OSError):
        parser.error("Invalid timing trace. Check the schema, clock and event order.")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
