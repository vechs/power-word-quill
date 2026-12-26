#!/usr/bin/env python3
"""Create and verify private offline PWQ Server backups on a trusted filesystem."""

import argparse
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sql(query):
    return subprocess.check_output(
        ["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", "-c", query],
        text=True, stderr=subprocess.DEVNULL,
    ).strip()


def offline_schema():
    require(sql("""SELECT count(*) FROM pg_stat_activity WHERE datname=current_database()
                AND pid<>pg_backend_pid() AND coalesce(backend_type,'client backend')='client backend'""") == "0",
            "Stop every PWQ server and disconnect other clients first.")
    version = sql("SELECT max(version) FROM schema_versions")
    require(version.isdecimal(), "Expected an initialised PWQ database.")
    # A maintenance shell may not inherit the server's S3 environment.
    # A bound database requires the same marker even with zero recordings.
    if sql("SELECT to_regclass('media_probe') IS NOT NULL") == "t":
        require(sql("SELECT NOT EXISTS (SELECT FROM media_probe)") == "t",
                "Database bound to S3. Back up audio/ and pwq/probe/ with the database.")
    return int(version)


def checksum(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def audio_files(directory, depth=0):
    require(stat.S_ISDIR(directory.lstat().st_mode), "Missing or unsafe audio directory.")
    for entry in directory.iterdir():
        mode = entry.lstat().st_mode
        if stat.S_ISDIR(mode) and depth == 0:
            yield from audio_files(entry, depth + 1)
        else:
            require(stat.S_ISREG(mode), "Unexpected subdirectory, link or special media file.")
            yield entry


def inventory(directory):
    database = directory / "database.dump"
    require(stat.S_ISREG(database.lstat().st_mode), "Missing or unsafe database dump.")
    files = {"database.dump": checksum(database)}
    for path in audio_files(directory / "audio"):
        files[path.relative_to(directory).as_posix()] = checksum(path)
    return files


def verified_manifest(directory):
    require(stat.S_ISDIR(directory.lstat().st_mode), "Expected a backup directory.")
    require({p.name for p in directory.iterdir()} == {"manifest.json", "audio", "database.dump"},
            "Unexpected or incomplete backup contents.")
    manifest = directory / "manifest.json"
    require(stat.S_ISREG(manifest.lstat().st_mode), "Missing or unsafe manifest.")
    record = json.loads(manifest.read_bytes())
    require(isinstance(record, dict) and record.get("format") == "pwq-backup-v1",
            "Unknown backup format.")
    require(record.get("files") == inventory(directory), "Backup checksum or inventory mismatch.")
    subprocess.run(["pg_restore", "--list", directory / "database.dump"],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return record


def verify(directory):
    return len(verified_manifest(directory)["files"]) - 1


def snapshot_time(record):
    try:
        stamp = dt.datetime.fromisoformat(record["created"])
        if stamp.tzinfo is not None:
            stamp = stamp.astimezone(dt.timezone.utc)
            if dt.datetime.fromtimestamp(0, dt.timezone.utc) < stamp <= dt.datetime.now(dt.timezone.utc):
                return stamp
    except (KeyError, OverflowError, TypeError, ValueError):
        pass
    raise ValueError("Expected a valid snapshot creation time.")


def retention(directory, daily, weekly):
    """Return a read-only proposal. Never remove a snapshot or trust its name for ordering."""
    require(1 <= daily <= 3650 and 0 <= weekly <= 520, "Choose 1–3650 days and 0–520 weeks.")
    require(stat.S_ISDIR(directory.lstat().st_mode), "Expected a private snapshot directory.")
    snapshots = []
    ignored = 0
    for path in directory.iterdir():
        if not re.fullmatch(r"pwq-[0-9]{8}T[0-9]{6}Z", path.name):
            ignored += 1
            continue
        record = verified_manifest(path)
        schema = record.get("schema")
        require(type(schema) is int and schema > 0, "Expected a valid snapshot schema.")
        snapshots.append((snapshot_time(record), path.name, schema))
    require(snapshots, "No timestamped PWQ snapshots found.")
    snapshots.sort(reverse=True)
    # Retain all copies from recent dates. Preserve an additional newest
    # snapshot per older ISO week and the latest for every schema version.
    days, daily_weeks, weeks, schemas = set(), set(), set(), set()
    protected, candidates = [], []
    for stamp, name, schema in snapshots:
        day, week = stamp.date(), stamp.isocalendar()[:2]
        keep = schema not in schemas
        schemas.add(schema)
        if day in days or len(days) < daily:
            days.add(day)
            daily_weeks.add(week)
            keep = True
        elif week not in daily_weeks and week not in weeks and len(weeks) < weekly:
            weeks.add(week)
            keep = True
        (protected if keep else candidates).append(name)
    complete = len(days) == daily and len(weeks) == weekly
    if not complete:
        protected = [name for _, name, _ in snapshots]
        candidates = []
    return {"version": 1, "complete": complete, "ignored": ignored,
            "days": len(days), "weeks": len(weeks),
            "keep": protected, "review_for_expiry": candidates}


def create(directory, media):
    require(os.environ.get("PGDATABASE"), "Set PGDATABASE and the libpq connection settings.")
    require("PWQ_S3_BUCKET" not in os.environ, "This tool requires a filesystem media snapshot.")
    require(stat.S_ISDIR(media.lstat().st_mode) and media.resolve() not in directory.resolve().parents,
            "Choose separate media and backup directories.")
    schema = offline_schema()
    # Reserve an entirely new private directory, even if a previous attempt failed.
    directory.mkdir(mode=0o700)
    subprocess.run(["pg_dump", "--no-password", "--format=custom", "--no-owner", "--no-privileges",
                    "--file", directory / "database.dump"], check=True, stderr=subprocess.DEVNULL)
    (directory / "audio").mkdir()
    for path in audio_files(media / "audio"):
        target = directory / path.relative_to(media)
        target.parent.mkdir(exist_ok=True)
        shutil.copyfile(path, target, follow_symlinks=False)
    files = inventory(directory)
    for row in sql("SELECT upload_id, start_byte, digest FROM audio_chunks").splitlines():
        upload, offset, digest = row.split("|")
        require(files.get(f"audio/{upload}/{offset}-{digest}") == digest,
                "A database chunk is missing or damaged. Audit the source media.")
    require(offline_schema() == schema, "Database schema changed during backup.")
    # Publish the manifest last. No partial backup will pass verification.
    pending = directory / "manifest.pending"
    pending.write_text(json.dumps({
        "format": "pwq-backup-v1", "created": dt.datetime.now(dt.timezone.utc).isoformat(),
        "schema": schema, "files": files,
    }, sort_keys=True) + "\n", encoding="utf-8")
    pending.rename(directory / "manifest.json")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="command")
    backup = commands.add_parser("create", help="Use libpq settings with all PWQ servers stopped")
    backup.add_argument("--media", type=Path, required=True, help="PWQ_MEDIA_DIR containing audio/")
    backup.add_argument("directory", type=Path, help="New directory under a private backup root")
    commands.add_parser("verify", help="Read only, no database connection").add_argument(
        "directory", type=Path)
    plan = commands.add_parser("plan-retention", help="Verify offline snapshots and print a read-only proposal")
    plan.add_argument("directory", type=Path, help="Private root containing pwq-YYYYMMDDTHHMMSSZ snapshots")
    plan.add_argument("--daily", type=int, default=7, help="Recent UTC dates to protect in full")
    plan.add_argument("--weekly", type=int, default=4, help="Older ISO weeks with at least one protected snapshot")
    args = parser.parse_args()
    os.umask(0o077)
    if args.command == "plan-retention":
        print(json.dumps(retention(args.directory, args.daily, args.weekly)))
        return
    if args.command == "create":
        create(args.directory, args.media)
    count = verify(args.directory)
    print(f"Backup verified, {count} media files.")


if __name__ == "__main__":
    try:
        main()
    except subprocess.CalledProcessError as exc:
        sys.exit(f"Backup failed in {exc.cmd[0]}. Check PostgreSQL tools, access and storage.")
    except (OSError, UnicodeError, json.JSONDecodeError):
        sys.exit("Backup failed. Check private paths, available space, tools and manifest.")
    except ValueError as exc:
        sys.exit(str(exc))
