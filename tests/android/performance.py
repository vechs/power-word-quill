"""Passive Android measurements for an explicitly selected synthetic session."""
import argparse
import json
import math
import re
import shlex
import subprocess
import sys
import time

PACKAGE = "local.powerwordquill.prototype"
PENDING = (1 << 63) - 1


def memory_kib(output):
    """Return PSS, or None when the OS denies access or the format changes."""
    match = re.search(r"\bTOTAL PSS:\s*(\d+)\b", output)
    return int(match[1]) if match else None


def surface(output, excluding=None):
    """Use one unambiguous native layer. Never report unrelated app windows."""
    # Android 15 prints a structural wrapper. Only the layer name through
    # its numeric sequence (not the parent or z order) is a --latency key.
    names = []
    for line in output.splitlines():
        line = line.strip()
        if line.startswith("RequestedLayerState{"):
            match = re.match(r"RequestedLayerState\{(.+?#\d+)(?:\s|\})", line)
            if not match:
                continue
            line = match[1]
        if line != excluding:
            names.append(line)
    target = re.escape(PACKAGE + "/dev.gpui.mobile.QuillActivity")
    native = [s for s in names if re.fullmatch(target + r"(?:#\d+)?", s)]
    candidates = [s for s in names if s.startswith("SurfaceView")
                  and re.search(r"(?:\s|\[)" + re.escape(PACKAGE) + "/", s)]
    buffers = [s for s in candidates if "BLAST" in s]
    choices = buffers or candidates or native
    return choices[0] if len(choices) == 1 else None


def frames(output):
    """SurfaceFlinger supplies refresh period then desired, actual, ready times."""
    lines = output.splitlines()
    if len(lines) < 2 or not lines[0].strip().isdigit():
        return None, []
    actual = set()
    for line in lines[1:]:
        fields = line.split()
        if len(fields) == 3 and fields[1].isdigit():
            stamp = int(fields[1])
            if 0 < stamp < PENDING:
                actual.add(stamp)
    return int(lines[0]), sorted(actual)


def percentile(values, pct):
    if not values:
        return None
    return sorted(values)[math.ceil(len(values) * pct / 100) - 1]


def measure(shell, scenario, seconds, pause=time.sleep):
    def pid():
        result = shell("pidof", PACKAGE).strip()
        if not result.isdigit():
            raise RuntimeError("Open the PWQ prototype first.")
        return result

    def memory():
        return memory_kib(shell("dumpsys", "meminfo", PACKAGE))

    def current(excluding=None):
        return surface(shell("dumpsys", "SurfaceFlinger", "--list"), excluding)

    process = pid()
    before = memory()
    layer = current()
    activity = None
    if scenario == "typing":
        if not layer:
            raise RuntimeError("Start on a single PWQ screen with no dialog open.")
        activity = layer
        print("Open a PWQ text field in the next 6 seconds.", file=sys.stderr)
        pause(6)
        dialog_layers = shell("dumpsys", "SurfaceFlinger", "--list")
        layer = surface(dialog_layers, activity)
        if not layer or surface(dialog_layers, layer) != activity:
            raise RuntimeError("Expected one PWQ text dialog above the activity.")
        print("Type synthetic text now and leave the dialog open.", file=sys.stderr)

    def latency():
        if not layer:
            return None, []
        return frames(shell("dumpsys", "SurfaceFlinger", "--latency", layer))

    refresh, baseline = latency()
    available = refresh is not None
    seen = set()
    cutoff = max(baseline, default=0)
    for _ in range(seconds * 2):
        pause(0.5)
        period, times = latency()
        available &= period is not None
        if period != refresh:
            refresh = None
        seen.update(stamp for stamp in times if stamp > cutoff)
    if process != pid():
        raise RuntimeError("PWQ restarted during the sample. Repeat the measurement.")
    if layer and current(activity) != layer:
        raise RuntimeError("The surface changed. Repeat with the same screen open.")
    after = memory()
    stamps = sorted(seen) if available else []
    gaps = [(b - a) / 1e6 for a, b in zip(stamps, stamps[1:])]
    return {
        "scenario": scenario,
        "pss_before_kib": before, "pss_after_kib": after,
        "refresh_period_ns": refresh,
        "presentation_count": len(stamps) if available else None,
        "interval_median_ms": percentile(gaps, 50),
        "interval_p95_ms": percentile(gaps, 95),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--scenario", choices=("idle", "scroll", "typing"), required=True)
    parser.add_argument("--seconds", default=15, type=int, choices=range(2, 61))
    parser.add_argument("--adb", default="adb")
    args = parser.parse_args()

    def shell(*args_for_phone):
        result = subprocess.run(
            [args.adb, "-s", args.serial, "shell", shlex.join(args_for_phone)],
            capture_output=True, text=True, timeout=10, check=False,
        )
        return result.stdout if result.returncode == 0 else ""

    start = time.monotonic()
    metrics = measure(shell, args.scenario, args.seconds)
    metrics["elapsed_seconds"] = round(time.monotonic() - start, 3)
    print(json.dumps(metrics))


if __name__ == "__main__":
    main()
