#!/usr/bin/env python3
"""Publish bounded PWQ host checks for a private node_exporter textfile collector."""

import argparse
import datetime as dt
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import time


def publish(directory, filename, measurements):
    """Replace one dedicated collector file only after every line is complete."""
    if not stat.S_ISDIR(directory.lstat().st_mode):
        raise ValueError("Expected a collector directory")
    dest = directory / filename
    if os.path.lexists(dest) and not stat.S_ISREG(dest.lstat().st_mode):
        raise ValueError("Unsafe destination")
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(dir=directory, mode="w", delete=False) as out:
            temporary = Path(out.name)
            # Allow the collector group to read these aggregate gauges.
            os.fchmod(out.fileno(), 0o640)
            for metric, (description, samples) in measurements.items():
                print(f"# HELP {metric} {description}", file=out)
                print(f"# TYPE {metric} gauge", file=out)
                for labels, value in samples:
                    print(f"{metric}{labels} {value}", file=out)
            out.flush()
            os.fsync(out.fileno())
        temporary.replace(dest)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def measure(path):
    if not stat.S_ISDIR(path.lstat().st_mode):
        raise ValueError("Expected an existing directory")
    stats = os.statvfs(path)
    unit = stats.f_frsize or stats.f_bsize
    if stats.f_blocks <= 0 or unit <= 0:
        raise ValueError("Unknown filesystem capacity")
    values = dict(up=1, size_bytes=stats.f_blocks * unit, available_bytes=max(0, stats.f_bavail) * unit,
                  read_only=int(bool(stats.f_flag & os.ST_RDONLY)))
    if stats.f_files > 0 and stats.f_favail >= 0:
        values.update(files=stats.f_files, files_available=stats.f_favail)
    return values


def collect_volumes(args):
    readings = {}
    success = True
    for kind in ("media", "database", "backups"):
        directory = getattr(args, kind)
        if directory is None:
            continue
        try:
            readings[kind] = measure(directory)
        except (OSError, ValueError):
            readings[kind] = {"up": 0}
            success = False
    metrics = {
        "pwq_volumes_checked_timestamp_seconds": ("Most recent volume check in Unix seconds.", [("", int(time.time()))])
    }
    for key, description in {
        "up": "Capacity reading available.",
        "size_bytes": "Total filesystem capacity in bytes.",
        "available_bytes": "Bytes available to unprivileged processes.",
        "read_only": "Filesystem mounted read only.",
        "files": "Total filesystem file slots where reported.",
        "files_available": "File slots available to unprivileged processes where reported.",
    }.items():
        samples = [(f'{{kind="{kind}"}}', values[key]) for kind, values in readings.items() if key in values]
        if samples:
            metrics["pwq_volume_" + key] = (description, samples)
    publish(args.collector, "pwq-volumes.prom", metrics)
    return success


def collect_backup(args):
    from backup import verified_manifest

    # Read metadata from the same manifest used to verify the snapshot. A new
    # run against an old snapshot must not advance its creation timestamp.
    created_at = None
    try:
        manifest = verified_manifest(args.snapshot)
        stamp = dt.datetime.fromisoformat(manifest["created"])
        if stamp.tzinfo is not None and 0 < stamp.timestamp() <= time.time():
            created_at = int(stamp.timestamp())
    except (KeyError, OSError, OverflowError, TypeError, ValueError, subprocess.CalledProcessError):
        pass
    metrics = {
        "pwq_backup_checked_timestamp_seconds": ("Most recent verification in Unix seconds.", [("", int(time.time()))]),
        "pwq_backup_verified": ("Latest private snapshot passed offline verification.", [("", int(created_at is not None))]),
    }
    if created_at is not None:
        metrics["pwq_backup_created_timestamp_seconds"] = (
            "Creation of the verified snapshot in Unix seconds.", [("", created_at)])
    publish(args.collector, "pwq-backup.prom", metrics)
    return created_at is not None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--collector", type=Path, required=True, help="Existing private textfile directory")
    commands = parser.add_subparsers(required=True, dest="command")
    volumes = commands.add_parser("volumes", help="Read filesystem capacity without inspecting contents")
    for kind in ("media", "database", "backups"):
        volumes.add_argument("--" + kind, type=Path, metavar="DIRECTORY")
    backup = commands.add_parser("backup", help="Verify a trusted offline filesystem backup")
    backup.add_argument("snapshot", type=Path, help="Backup directory created by deployment/backup.py")
    args = parser.parse_args()
    if args.command == "backup":
        if args.collector.resolve().is_relative_to(args.snapshot.resolve()):
            parser.error("Keep the collector directory outside the private backup")
        if not collect_backup(args):
            sys.exit("Backup verification failed. Check the private snapshot, creation time and pg_restore.")
        return
    if not (args.media or args.database or args.backups):
        parser.error("Choose at least one volume")
    if not collect_volumes(args):
        sys.exit("A PWQ volume could not be measured. Check mounts and permissions.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError):
        sys.exit("Unable to publish PWQ metrics. Check the private collector directory.")
