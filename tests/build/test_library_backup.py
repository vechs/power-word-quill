"""Run an encrypted backup and two restores without reading a real campaign."""
import importlib.util
import json
import os
from pathlib import Path
import secrets
import subprocess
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
            with self.assertRaises(FileExistsError):
                db.restore(target, version)
        db.run("check", "--read-data")
        self.assertEqual(db.retention(False), 0)
        with self.assertRaises(ValueError):
            db.restore(self.root / "nested", "latest")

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
