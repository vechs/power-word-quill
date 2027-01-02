"""Pure local requests and disposable SQLite. No network or real credentials."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from io import BytesIO
import json
import os
from pathlib import Path
import secrets
import shutil
import sqlite3
import subprocess
import tempfile
import unittest
from uuid import uuid4

from example import count_publication
from pwq_plugin import service


class Starter(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.key = self.root / "plugin.token"
        self.key.write_text(secrets.token_hex(32))
        self.db = self.root / "events.sqlite"
        self.event = {
            "id": str(uuid4()), "type": "session.published.v1",
            "data": {k: str(uuid4()) for k in ("workspace", "campaign", "session")},
        }
        self.create()

    def create(self, handler=count_publication):
        self.app = service(self.key, self.db, str.strip, {"session.published.v1": handler})

    def request(self, path, body=None, **options):
        raw = b"" if body is None else json.dumps(body, ensure_ascii=False).encode()
        env = {
            "HTTP_AUTHORIZATION": "Bearer " + self.key.read_text(),
            "PATH_INFO": "/v1/" + path,
            "REQUEST_METHOD": "GET" if body is None else "POST",
            "CONTENT_TYPE": "application/json",
            "CONTENT_LENGTH": str(len(raw)),
            "wsgi.input": BytesIO(raw),
            **options,
        }
        status = []
        response = b"".join(self.app(env, lambda line, _: status.append(int(line[:3]))))
        return status[0], json.loads(response) if response else None

    def test_credentials(self):
        for path in ("health", "events", "transform"):
            self.assertEqual(self.request(path, HTTP_AUTHORIZATION="Bearer incorrect"), (401, None))
        self.key.write_text("short")
        with self.assertRaises(ValueError):
            self.create()

    def test_contract(self):
        self.assertEqual(self.request("health"), (200, {"status": "ok", "api": 1}))
        self.assertEqual(self.request("transform", {"input": "  🔔 "}), (200, {"output": "🔔"}))
        self.assertEqual(self.request("transform", {"input": "🐉" * 16385}), (400, None))
        self.assertEqual(self.request("transform", {"input": "ok"}, CONTENT_LENGTH="500000"), (413, None))
        self.assertEqual(self.request("transform", {"input": "ok", "extra": True}), (400, None))
        self.assertEqual(self.request("events", dict(self.event, data={})), (400, None))
        self.assertEqual(self.request("events", dict(self.event, type="account.created.v1")), (400, None))
        self.assertFalse(self.db.exists())

    def test_durable_receipts(self):
        with ThreadPoolExecutor(4) as pool:
            results = list(pool.map(lambda _: self.request("events", self.event), range(8)))
        self.assertEqual(results, [(204, None)] * 8)
        self.create()
        self.assertEqual(self.request("events", self.event), (204, None))
        self.event["data"]["session"] = str(uuid4())
        self.assertEqual(self.request("events", self.event), (409, None))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT n FROM counters").fetchall(), [(1,)])

    def test_rollback(self):
        def interrupted(db, data):
            count_publication(db, data)
            raise RuntimeError("simulated failure")

        self.create(interrupted)
        self.assertEqual(self.request("events", self.event), (503, None))
        self.create()
        self.assertEqual(self.request("events", self.event), (204, None))
        with closing(sqlite3.connect(self.db)) as db:
            self.assertEqual(db.execute("SELECT n FROM counters").fetchall(), [(1,)])

    @unittest.skipUnless(os.environ.get("PWQ_SERVER"), "Set PWQ_SERVER for Rust manifest checks")
    def test_host_registration(self):
        for name in ("plugin.yaml", "registry.yaml"):
            shutil.copy(Path(__file__).with_name(name), self.root)
        env = {"PWQ_DATABASE_URL": "postgres://localhost/synthetic", "PWQ_PLUGIN_REGISTRY": "registry.yaml"}
        subprocess.run([Path(os.environ["PWQ_SERVER"]).resolve(), "--check-config"],
                       cwd=self.root, env=env, timeout=10, check=True)


if __name__ == "__main__":
    unittest.main()
