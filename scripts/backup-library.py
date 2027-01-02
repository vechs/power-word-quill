#!/usr/bin/env python3
"""Encrypted, incremental offline backups of one PWQ desktop transcript root."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import uuid

CATALOG = ".call-notes-campaigns.json"
READY = "pwq-desktop-v1"
PENDING = "pwq-unverified"
EXCLUDE = [".foundry.json", "campaign.sqlite3", "campaign.sqlite3-*", "*.session/waveform.png"]
SNAPSHOT = re.compile("[a-f0-9]{64}")


def disjoint(directory, other):
    if directory in (other, *other.parents) or other in directory.parents:
        raise ValueError("Use separate paths for the archive, backups, key and restore.")


def identity(meta):
    return (meta.st_dev, meta.st_ino, meta.st_mode, meta.st_size, meta.st_mtime_ns, meta.st_ctime_ns)


def inventory(root):
    """Check metadata twice so an active recording cannot quietly look complete."""
    found = {}
    todo = [root]
    while todo:
        folder = todo.pop()
        for path in folder.iterdir():
            meta = path.lstat()
            if stat.S_ISDIR(meta.st_mode):
                todo.append(path)
            elif not stat.S_ISREG(meta.st_mode):
                raise ValueError("Move links or special files outside the archive first.")
            found[path.relative_to(root)] = identity(meta)
    catalog = json.loads((root / CATALOG).read_text(encoding="utf-8"))
    if not isinstance(catalog, dict) or not isinstance(catalog.get("campaigns"), list):
        raise ValueError("Choose the desktop transcript root containing the campaign catalogue.")
    for row in catalog["campaigns"]:
        if not isinstance(row, dict) or not isinstance(row.get("id"), str):
            raise ValueError("Invalid campaign catalogue.")
        uuid.UUID(row["id"])
    return found


def excluded(relative):
    """Match Restic --iexclude on each component, including excluded directories."""
    path = Path(str(relative).lower())
    return any(item.match(pattern) for item in (path, *path.parents) for pattern in EXCLUDE)


def digest(path, expected):
    # Refuse a substituted file before hashing. Bound memory on multi-hour audio.
    def opener(name, flags):
        return os.open(name, flags | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0))

    result = hashlib.sha256()
    with open(path, "rb", opener=opener) as stream:
        opened = os.fstat(stream.fileno())
        if identity(opened) != expected:
            raise ValueError("Library changed before verification. Quit PWQ and retry.")
        remaining = opened.st_size
        while remaining:
            chunk = stream.read(min(remaining, 1024 * 1024))
            if not chunk:
                raise ValueError("Incomplete file read. Quit PWQ and retry.")
            result.update(chunk)
            remaining -= len(chunk)
        if stream.read(1) or identity(os.fstat(stream.fileno())) != expected:
            raise ValueError("Library changed during verification. Quit PWQ and retry.")
    return result.digest()


def manifest(root, files, *, original):
    # Never exclude anything from the restored side. Even an unexpected cache
    # or Foundry credential makes it unsafe to call this a clean restore.
    return {path: None if stat.S_ISDIR(meta[2]) else digest(root / path, meta)
            for path, meta in files.items() if not original or not excluded(path)}


class Library:
    def __init__(self, repo, key):
        self.repo = repo.resolve(strict=True)
        self.key = key.resolve(strict=True)
        disjoint(self.repo, self.key)
        if not self.repo.is_dir() or not (self.repo / "config").is_file():
            raise ValueError("Initialise a dedicated local Restic repository first.")
        if not self.key.is_file() or (os.name == "posix" and (self.key.stat().st_mode & 0o077
                                                               or self.key.stat().st_uid != os.geteuid())):
            raise ValueError("Use a private password file readable only by its owner.")
        self.program = shutil.which("restic")
        if not self.program:
            raise ValueError("Install Restic first.")
        self.program = str(Path(self.program).resolve(strict=True))

    def run(self, *args, cwd=None):
        # Never inherit another repository, key command, log or cloud target.
        env = {k: v for k, v in os.environ.items() if not k.startswith("RESTIC_")}
        result = subprocess.run(
            [self.program, "--repo", "local:" + str(self.repo), "--password-file", str(self.key),
             "--no-cache", "--json", *args], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
            capture_output=True, check=False)
        if result.returncode:
            raise ValueError(f"Restic {args[0]} failed ({result.returncode}). Check access, space and repository health.")
        return result.stdout

    def snapshots(self):
        items = json.loads(self.run("snapshots")) or []
        if any(s.get("tags") not in ([READY], [PENDING]) for s in items):
            raise ValueError("Use a dedicated repository for this library.")
        if any(len(s["paths"]) != 1 for s in items) or len({s["paths"][0] for s in items}) > 1:
            raise ValueError("Use one library per repository.")
        return sorted(items, key=lambda s: s["time"], reverse=True)

    def backup(self, source):
        root = source.resolve(strict=True)
        disjoint(root, self.repo)
        disjoint(root, self.key)
        before = inventory(root)
        # Only publish the stable tag after a successful scan. Interrupted
        # snapshots remain separate and never become the default restore.
        if any(s["paths"] != [str(root)] for s in self.snapshots()):
            raise ValueError("This repository belongs to a different transcript root.")
        exclusions = [opt for pattern in EXCLUDE for opt in ("--iexclude", pattern)]
        output = self.run("backup", "--tag", PENDING, *exclusions, ".", cwd=root)
        summary = json.loads(output.splitlines()[-1])
        snapshot = summary.get("snapshot_id", "")
        if not SNAPSHOT.fullmatch(snapshot) or before != inventory(root):
            raise ValueError("Archive changed or snapshot was incomplete. Quit PWQ and retry.")
        self.run("tag", "--set", READY, snapshot)
        return summary

    def restore(self, into, snapshot):
        target = into.resolve()
        disjoint(target, self.repo)
        disjoint(target, self.key)
        items = self.snapshots()
        for item in items:
            for path in item["paths"]:
                disjoint(Path(path).resolve(), target)
        choice = next((s for s in items if s["tags"] == [READY]
                       and snapshot in ("latest", s["id"])), None)
        if choice is None or not SNAPSHOT.fullmatch(choice["id"]):
            raise ValueError("Select a complete snapshot by its full ID or latest.")
        # Refuse existing directories, even empty ones. Never replace an archive.
        if into.is_symlink():
            raise ValueError("Choose a new, separate restore directory.")
        target.mkdir(mode=0o700)
        self.run("restore", choice["id"], "--target", str(target), "--verify")
        files = inventory(target)
        if any(p.name.casefold() == ".foundry.json" for p in files):
            raise ValueError("Unexpected Foundry registration. Do not open this restore.")
        return len(files)

    def verify_restore(self, source, restored):
        """Compare two closed trees without writing a plaintext inventory to disk."""
        if source.is_symlink() or restored.is_symlink():
            raise ValueError("Choose the original and restored directories directly.")
        root, target = source.resolve(strict=True), restored.resolve(strict=True)
        disjoint(root, target)
        for folder in (root, target):
            disjoint(folder, self.repo)
            disjoint(folder, self.key)
        before, after = inventory(root), inventory(target)
        # A hard link to the original would pass a digest check without
        # providing an independent copy. Restic may preserve links within a tree.
        original_files = {meta[:2] for meta in before.values() if meta[1]}
        if any(meta[:2] in original_files for meta in after.values()):
            raise ValueError("Choose a restore independent of the original library.")
        expected = manifest(root, before, original=True)
        actual = manifest(target, after, original=False)
        if before != inventory(root) or after != inventory(target):
            raise ValueError("Library changed during verification. Quit PWQ and retry.")
        missing = len(expected.keys() - actual.keys())
        extra = len(actual.keys() - expected.keys())
        changed = sum(expected[p] != actual[p] for p in expected.keys() & actual.keys())
        if missing or extra or changed:
            raise ValueError(f"Restore mismatch. Missing {missing}, extra {extra}, changed {changed}. "
                             "Keep the original and verify the selected snapshot.")
        files = sum(value is not None for value in expected.values())
        return files, len(expected) - files

    def retention(self, apply):
        if not any(s["tags"] == [READY] for s in self.snapshots()):
            raise ValueError("No completed snapshots.")
        policy = ("--tag", READY, "--keep-last", "2", "--keep-daily", "7",
                  "--keep-weekly", "4", "--keep-monthly", "12")
        result = self.run("forget", *policy, *([] if apply else ["--dry-run"]))
        return sum(len(group.get("remove") or []) for group in json.loads(result) or [])


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--repository", required=True, type=Path)
    cli.add_argument("--password-file", required=True, type=Path)
    commands = cli.add_subparsers(dest="action", required=True)
    commands.add_parser("backup").add_argument("root", type=Path)
    commands.add_parser("list")
    commands.add_parser("check")
    restore = commands.add_parser("restore")
    restore.add_argument("into", type=Path)
    restore.add_argument("--snapshot", default="latest")
    compare = commands.add_parser("verify-restore", help="Compare a closed library and its restored copy.")
    compare.add_argument("original", type=Path)
    compare.add_argument("restored", type=Path)
    commands.add_parser("retention").add_argument("--apply", action="store_true")
    args = cli.parse_args()
    db = Library(args.repository, args.password_file)
    if args.action == "backup":
        stats = db.backup(args.root)
        print(f"Snapshot complete. Unchanged files {stats['files_unmodified']}, added bytes {stats['data_added']}.")
    elif args.action == "list":
        for s in db.snapshots():
            print(s["time"], s["id"], "ready" if s["tags"] == [READY] else "unverified")
    elif args.action == "check":
        db.run("check", "--read-data")
        print("Restic verified the repository and read all data.")
    elif args.action == "restore":
        print(f"Verified restore with {db.restore(args.into, args.snapshot)} files and directories.")
    elif args.action == "verify-restore":
        files, directories = db.verify_restore(args.original, args.restored)
        print(f"Restored contents match. Verified SHA-256 for {files} files and checked {directories} directories.")
    else:
        count = db.retention(args.apply)
        print(f"{'Removed' if args.apply else 'Would remove'} {count} snapshot references.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as exc:
        sys.exit(str(exc))
    except (OSError, KeyError, TypeError, IndexError):
        sys.exit("Backup operation failed. Check paths, access and storage, and keep the original archive.")
