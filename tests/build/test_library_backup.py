"""Run an encrypted backup and two restores without reading a real campaign."""
import importlib.util
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import uuid


spec = importlib.util.spec_from_file_location(
    "backup", Path(__file__).resolve().parents[2] / "scripts/backup-library.py")
backup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(backup)


class Archive(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.tmp = Path(temp.name).resolve()
        self.root = self.tmp / "Player library"
        self.repo = self.tmp / "backup"
        self.key = self.tmp / "synthetic.key"
        self.key.write_text(secrets.token_hex(24))
        self.key.chmod(0o600)
        self.campaign = self.root / "Lantern" / ".callnotes"
        self.campaign.mkdir(parents=True)
        self.package = self.campaign / (str(uuid.uuid4()) + ".session")
        self.package.mkdir()
        (self.root / backup.CATALOG).write_text(json.dumps({"campaigns": [
            {"name": "Lantern", "id": str(uuid.uuid4()), "serverName": "Synthetic"}]}))

    def init(self):
        env = {k: v for k, v in os.environ.items() if not k.startswith("RESTIC_")}
        subprocess.run(["restic", "-r", self.repo, "--password-file", self.key, "--no-cache",
                        "init"], env=env, check=True, capture_output=True)
        return backup.Library(self.repo, self.key)

    def test_restore_shared_audio_and_older_entries(self):
        db = self.init()
        relative = Path("Lantern/.callnotes")
        audio = relative / "SharedAudio" / self.package.name / "recording.wav"
        (self.root / audio).parent.mkdir(parents=True)
        data = os.urandom(2_000_000)
        (self.root / audio).write_bytes(data)
        journal = relative / self.package.name / "feed-journal.jsonl"
        (self.root / journal).write_text('{"seq":1}\n')
        legacy = relative / "older.jsonl"
        (self.root / legacy).write_text('{"text":"Old archive"}\n')
        (self.campaign / ".foundry.json").write_text("synthetic only")
        (self.campaign / "campaign.sqlite3-wal").write_text("cache")
        (self.package / "waveform.png").write_text("preview")
        (self.campaign / "CAMPAIGN.sqlite3").write_text("cache")
        (self.campaign / "waveform.png").write_bytes(b"keep outside sessions")
        first = db.backup(self.root)
        first_id = db.snapshots()[0]["id"]
        (self.root / journal).write_text('{"seq":1}\n{"seq":2}\n')
        second = db.backup(self.root)
        self.assertGreater(second["files_unmodified"], 1)
        self.assertLess(second["data_added"], first["data_added"])
        for name, version, rows in [("first", first_id, 1), ("latest", "latest", 2)]:
            target = self.tmp / name
            db.restore(target, version)
            self.assertEqual((target / audio).read_bytes(), data)
            self.assertEqual(len((target / journal).read_text().splitlines()), rows)
            self.assertEqual((target / legacy).read_text(), (self.root / legacy).read_text())
            self.assertFalse((target / relative / ".foundry.json").exists())
            self.assertFalse((target / relative / "campaign.sqlite3-wal").exists())
            self.assertFalse((target / journal.parent / "waveform.png").exists())
            if version == "latest":
                files, directories = db.verify_restore(self.root, target)
                self.assertEqual(files, 5)
                self.assertGreater(directories, 0)
            else:
                with self.assertRaisesRegex(ValueError, "changed 1"):
                    db.verify_restore(self.root, target)
            with self.assertRaises(FileExistsError):
                db.restore(target, version)
        db.run("check", "--read-data")
        self.assertEqual(db.retention(False), 0)
        with self.assertRaises(ValueError):
            db.restore(self.root / "nested", "latest")

    def test_restore_drill_detects_content_changes_and_hides_private_names(self):
        db = self.init()
        note = self.campaign / "Notebook.json"
        journal = self.package / "feed-journal.jsonl"
        audio = self.package / "recording.wav"
        note.write_text(json.dumps({"text": "Private fixture", "link": self.package.name}))
        journal.write_text('{"seq":1,"text":"Corrected","recording_offset":2.75}\n')
        audio.write_bytes(b"a" * (2 * 1024 * 1024) + b"b")
        attachment = self.campaign / "illustration.png"
        attachment.write_bytes(b"synthetic image")
        empty = self.campaign / "Empty collection"
        empty.mkdir()
        db.backup(self.root)
        target = self.tmp / "Recovery"
        db.restore(target, "latest")
        command = [sys.executable, spec.origin, "--repository", self.repo, "--password-file",
                   self.key, "verify-restore", self.root, target]
        good = subprocess.run(command, check=True, text=True, capture_output=True)
        self.assertIn("SHA-256 for 5 files", good.stdout)
        (target / note.relative_to(self.root)).write_text("modified")
        with (target / audio.relative_to(self.root)).open("r+b") as stream:
            stream.seek(-1, os.SEEK_END)
            stream.write(b"c")
        (target / attachment.relative_to(self.root)).unlink()
        (target / empty.relative_to(self.root)).rmdir()
        (target / ".foundry.json").write_text("unexpected credential")
        (target / "Duplicate campaign").mkdir()
        bad = subprocess.run(command, check=False, text=True, capture_output=True)
        self.assertNotEqual(bad.returncode, 0)
        self.assertIn("Missing 2, extra 2, changed 2", bad.stderr)
        for hidden in ["Lantern", self.package.name, "Private fixture", "Notebook", "credential"]:
            self.assertNotIn(hidden, bad.stdout + bad.stderr)
        self.assertIn("Private fixture", note.read_text())
        self.assertEqual(audio.read_bytes()[-1:], b"b")

    def test_restore_drill_rejects_links_and_changing_inputs(self):
        db = self.init()
        note = self.campaign / "Notebook.json"
        note.write_text("synthetic")
        db.backup(self.root)
        target = self.tmp / "Recovery"
        db.restore(target, "latest")
        with self.assertRaises(ValueError):
            db.verify_restore(self.root, self.root)
        with self.assertRaises(ValueError):
            db.verify_restore(self.root, self.package)
        if os.name == "posix":
            alias = self.tmp / "alias"
            alias.symlink_to(target)
            with self.assertRaises(ValueError):
                db.verify_restore(self.root, alias)
            link = target / "unsafe"
            link.symlink_to(note)
            with self.assertRaises(ValueError):
                db.verify_restore(self.root, target)
            link.unlink()
            os.link(note, link)
            with self.assertRaisesRegex(ValueError, "independent"):
                db.verify_restore(self.root, target)
            link.unlink()

        real_digest = backup.digest

        def concurrent_write(path, expected):
            result = real_digest(path, expected)
            if path == note:
                (self.campaign / "arrived-late").write_text("new attachment")
            return result

        with patch.object(backup, "digest", side_effect=concurrent_write):
            with self.assertRaisesRegex(ValueError, "Library changed"):
                db.verify_restore(self.root, target)

    def test_retention_is_explicit_and_keeps_the_last_two_revisions(self):
        db = self.init()
        for number in range(3):
            (self.campaign / "Notebook.json").write_text(json.dumps({"revision": number}))
            db.backup(self.root)
        prior = db.snapshots()
        self.assertEqual(len(prior), 3)
        preview = db.retention(False)
        self.assertEqual(prior, db.snapshots())
        self.assertEqual(db.retention(True), preview)
        self.assertEqual(prior[:2], db.snapshots()[:2])

    def test_rejects_unstable_source_and_unsafe_paths(self):
        db = self.init()
        with self.assertRaises(ValueError):
            db.backup(self.tmp)
        with self.assertRaises(ValueError):
            db.backup(self.repo)
        if os.name == "posix":
            link = self.campaign / "outside"
            link.symlink_to(self.tmp)
            with self.assertRaises(ValueError):
                db.backup(self.root)
            link.unlink()
        with patch.object(backup, "inventory", side_effect=[{}, {"new": (0,)}]):
            with self.assertRaisesRegex(ValueError, "Archive changed"):
                db.backup(self.root)
        self.assertEqual(db.snapshots()[0]["tags"], [backup.PENDING])
        with self.assertRaises(ValueError):
            db.restore(self.tmp / "new", "latest")


if __name__ == "__main__":
    unittest.main()
