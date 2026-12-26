"""Offline four-channel transport budget and packet trace analysis. No audio or radio."""
import argparse
import csv
import json
import math
from pathlib import Path

RATE = 16_000
FRAMES = 80  # 5 ms
PAYLOAD = FRAMES * 4 * 2
HEADERS = 16 + 8 + 20  # example metadata + UDP + IPv4, before protection and link overhead
PACKETS_PER_SECOND = RATE // FRAMES
MAX_ROWS = PACKETS_PER_SECOND * 3600
COLUMNS = ["first_sample", "capture_us", "arrival_us"]


def synthetic():
    """60 s with a 50 ppm fast sample clock, periodic loss, jitter and duplicates."""
    arrivals = []
    for index in range(60 * PACKETS_PER_SECOND):
        if index % 251 == 8:
            continue
        sample = index * FRAMES
        capture = round(sample * 1_000_000 / (RATE * 1.000050))
        arrival = capture + 5000 + 4000 + (index * 1777) % 3000
        if index % 131 == 3:
            arrival += 45_000
        arrivals.append((sample, capture, arrival))
        if index % 373 == 6:
            arrivals.append((sample, capture, arrival + 100))
    return sorted(arrivals, key=lambda packet: packet[2])


def read_trace(file):
    rows = csv.reader(file)
    if next(rows, None) != COLUMNS:
        raise ValueError("Expected " + ",".join(COLUMNS))
    for row in rows:
        if len(row) != 3 or any(not cell.isascii() or not cell.isdecimal()
                                or len(cell) > 19 for cell in row):
            raise ValueError("Expected three nonnegative integer fields")
        yield tuple(map(int, row))


def quantiles(values):
    ordered = sorted(values)
    return {name: round(ordered[math.ceil(q * len(ordered)) - 1] / 1000, 3)
            for name, q in (("p50", .5), ("p95", .95), ("p99", .99), ("max", 1))}


def analyse(rows, shared_clock, deadline_ms):
    captures = {}
    transit = []
    previous = -1
    high = -1
    duplicates = reordered = 0
    for index, (sample, capture, arrival) in enumerate(rows):
        if index >= MAX_ROWS:
            raise ValueError("Split traces at 720000 rows or fewer")
        if arrival < previous or sample % FRAMES or (shared_clock and capture > arrival):
            raise ValueError("Check arrival order, clock basis and 80-frame boundaries")
        if index == 0:
            first_arrival = arrival
        previous = arrival
        if sample in captures:
            if captures[sample] != capture:
                raise ValueError("Conflicting sample times. Split traces at clock resets")
            duplicates += 1
            continue
        if sample < high:
            reordered += 1
        high = max(sample, high)
        captures[sample] = capture
        transit.append(arrival - capture)

    if len(captures) < 2:
        raise ValueError("At least two different packets are required")
    positions = sorted(captures)
    if any(captures[a] >= captures[b] for a, b in zip(positions, positions[1:])):
        raise ValueError("Sample clock reversed or stopped")
    first = positions[0]
    expected = (high - first) // FRAMES + 1
    elapsed_us = captures[high] - captures[first]
    ppm = ((high - first) * 1_000_000 / (elapsed_us * RATE) - 1) * 1_000_000
    floor = min(transit)
    report = {
        "payload_bytes": PAYLOAD,
        "packets_per_second": PACKETS_PER_SECOND,
        "nominal_payload_bps": PAYLOAD * 8 * PACKETS_PER_SECOND,
        "nominal_ipv4_udp_metadata_bps": (PAYLOAD + HEADERS) * 8 * PACKETS_PER_SECOND,
        "unique_packets": len(captures),
        "missing_between_endpoints": expected - len(captures),
        "duplicate_packets": duplicates,
        "reordered_packets": reordered,
        "received_payload_bps": round(len(captures) * PAYLOAD * 8 * 1_000_000 /
                                      (previous - first_arrival + 5000)),
        "sample_clock_ppm_vs_capture_timer": round(ppm, 3),
        "projected_drift_ms_12h": round(ppm * .001 * 12 * 3600, 2),
        "transit_above_minimum_ms": quantiles(d - floor for d in transit),
        "capture_to_arrival_ms": None,
        "deadline_ms": None,
        "late_unique_packets": None,
    }
    if shared_clock:
        report.update(capture_to_arrival_ms=quantiles(transit), deadline_ms=deadline_ms,
                      late_unique_packets=sum(d > deadline_ms * 1000 for d in transit))
    return report


def self_test():
    import io
    rows = list(read_trace(io.StringIO(
        "first_sample,capture_us,arrival_us\n"
        "0,0,7000\n160,10000,17000\n80,5000,18000\n80,5000,18001\n320,20000,30000\n")))
    result = analyse(rows, True, 10)
    assert result["nominal_payload_bps"] == 1_024_000
    assert result["nominal_ipv4_udp_metadata_bps"] == 1_094_400
    assert result["missing_between_endpoints"] == result["duplicate_packets"] == 1
    assert result["reordered_packets"] == result["late_unique_packets"] == 1
    assert result["sample_clock_ppm_vs_capture_timer"] == 0
    assert result["capture_to_arrival_ms"]["max"] == 13
    assert analyse(rows, False, 10)["capture_to_arrival_ms"] is None
    assert abs(analyse(synthetic(), True, 30)["sample_clock_ppm_vs_capture_timer"] - 50) < .1
    for bad in [[], rows[::-1], rows + [(320, 22_000, 35_000)],
                rows + [(401, 25_000, 35_000)], rows + [(400, 15_000, 35_000)]]:
        try:
            analyse(bad, True, 10)
        except ValueError:
            continue
        raise AssertionError("Invalid trace accepted")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--trace", type=Path)
    mode.add_argument("--self-test", action="store_true")
    parser.add_argument("--shared-clock", action="store_true",
                        help="Both timestamp columns use one independently verified timebase")
    parser.add_argument("--deadline-ms", type=int, default=30)
    args = parser.parse_args()
    if args.self_test:
        self_test()
        print("Offline packet analysis tests passed")
        return
    if args.deadline_ms <= 0:
        parser.error("Deadline must be positive")
    try:
        if args.trace:
            with args.trace.open(encoding="ascii", newline="") as file:
                report = analyse(read_trace(file), args.shared_clock, args.deadline_ms)
            report["source"] = "supplied metadata"
        else:
            report = analyse(synthetic(), True, args.deadline_ms)
            report["source"] = "synthetic, no radio or device"
    except (OSError, ValueError, csv.Error) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
