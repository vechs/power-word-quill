"""Optional integration test against the separate FoundryVTT checkout."""
import asyncio
from dataclasses import replace
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
CONNECTOR = Path(os.environ.get("PWQ_CONNECTOR_DIR", ROOT / "FoundryVTT"))
sys.path.insert(0, str(CONNECTOR / "relay"))
import test_server
from snapshots import SnapshotConfig


def setUpModule():
    # A cold build or another Cargo job can outlive the relay handshake deadline.
    # Resolve the actual libtest binary before obtaining any short-lived tickets.
    global desktop_tests
    output = subprocess.check_output([
        "cargo", "test", "--locked", "-p", "quill_core", "--lib", "--no-run",
        "--message-format=json-render-diagnostics",
        "--target-dir", os.environ.get("CARGO_TARGET_DIR", ".build/gpui-desktop"),
    ], cwd=ROOT)
    desktop_tests, = (row["executable"] for row in map(json.loads, output.splitlines())
                      if row["reason"] == "compiler-artifact"
                      and row["target"]["name"] == "quill_core" and row.get("executable"))
    tests = subprocess.check_output([desktop_tests, "--list", "--ignored"], text=True)
    for name in ("foundry::library::tests::automatic_tls", "foundry::library::tests::library_tls",
                 "foundry::tests::relay_tls"):
        if f"{name}: test" not in tests.splitlines():
            raise RuntimeError(f"Missing relay integration test {name}")


class AutomaticLibrary(test_server.RelayFixture):
    """Exercise the real Rust scheduler, TLS relay, SQLite and JS projection together."""

    async def asyncSetUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        storage = SnapshotConfig(str(Path(folder.name) / "library.sqlite3"))
        application = test_server.application
        with patch.object(test_server, "application", lambda cfg: application(replace(cfg, snapshots=storage))):
            await super().asyncSetUp()

    async def test_automatic_library(self):
        await self.roster()
        publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
        self.assertEqual((await publisher.receive_json(timeout=2))["library"], 2)
        await publisher.send_json({"library": 2, "enable": True})
        bridge = await asyncio.create_subprocess_exec(
            "node", str(CONNECTOR / "tests/library-bridge.mjs"),
            stdin=asyncio.subprocess.PIPE, stdout=asyncio.subprocess.PIPE)
        desktop = await asyncio.create_subprocess_exec(
            desktop_tests, "--exact", "foundry::library::tests::automatic_tls", "--ignored",
            cwd=ROOT, env=dict(os.environ, CN_TEST_PORT=str(self.client.server.port),
                              CN_TEST_CERT=str(self.cert)))
        try:
            seen = set()
            while True:
                packet = await publisher.receive_json(timeout=10 if seen else 120)
                if packet.get("close"):
                    break
                request = packet["request"]
                if request["op"] != "list":
                    self.assertEqual(packet["snapshot"], 1)
                if request["op"] == "read":
                    self.assertNotIn(request["uuid"], seen)
                    seen.add(request["uuid"])
                bridge.stdin.write(json.dumps(packet).encode() + b"\n")
                await bridge.stdin.drain()
                while True:
                    frame = await asyncio.wait_for(bridge.stdout.readline(), 5)
                    self.assertNotIn(b"PRIVATE", frame)
                    await publisher.send_str(frame.decode())
                    if json.loads(frame)["last"]:
                        break
            await publisher.close()
            bridge.stdin.close()
            self.assertEqual(await asyncio.wait_for(bridge.wait(), 5), 0)
            self.assertIn("Compendium.world.guide.Item.key", seen)
            self.assertEqual(await asyncio.wait_for(desktop.wait(), 15), 0)
        finally:
            for child in (desktop, bridge):
                if child.returncode is None:
                    child.kill()
                    await child.wait()


class Desktop(test_server.Session):
    async def test_library(self):
        gm = await self.roster()
        publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
        self.assertEqual((await publisher.receive_json(timeout=2))["library"], 2)
        await publisher.send_json({"library": 2, "enable": True})
        process = await asyncio.create_subprocess_exec(
            desktop_tests, "--exact", "foundry::library::tests::library_tls", "--ignored",
            cwd=ROOT, env=dict(os.environ, CN_TEST_PORT=str(self.client.server.port),
                              CN_TEST_CERT=str(self.cert)))
        try:
            doc = {"kind": "journal", "name": "Crossing", "parent": "Roads", "access": "observer",
                   "uuid": "JournalEntry.road.JournalEntryPage.bridge", "revision": "0" * 64,
                   "managed": False, "links": [], "audience": []}
            quest = {**doc, "name": "Find the key", "subtype": "quest",
                     "uuid": "JournalEntry.road.JournalEntryPage.key"}
            key = {**doc, "name": "Tide key", "kind": "item", "parent": "", "uuid": "Item.key"}
            listing = await publisher.receive_json(timeout=120)
            self.assertEqual(listing["request"], {"op": "list"})
            self.assertEqual(listing["sync"], 1)
            envelope = {"library": 2, "session": listing["session"]}
            response = {"op": "list", "world": "game", "user": "a", "name": "Alex", "gm": False,
                        "seq": 1, "packs": [{"id": "world.guide", "name": "Gear", "kind": "item"}],
                        "players": [], "docs": [doc, quest, key], "truncated": False}
            await publisher.send_json({**envelope, "last": True, "chunk": json.dumps(response)})
            for entry, text in [(doc, "The bridge is open."), (quest, "Ask the keeper."), (key, "Brass key.")]:
                request = await publisher.receive_json(timeout=5)
                self.assertEqual(request["request"], {"op": "read", "uuid": entry["uuid"]})
                self.assertEqual(request["rich"], 1)
                page = {"op": "read", "doc": {**entry, "text": text, "secret": ""}}
                if entry is quest:
                    page["doc"]["blocks"] = [{"kind": "bullet", "level": 0,
                                              "runs": [{"text": text, "uuid": key["uuid"]}]}]
                if entry is key:
                    page["doc"]["details"] = [{"label": "Quantity", "value": "1"}]
                    page["doc"]["blocks"] = [{"kind": "paragraph", "runs": [{"text": text, "bold": True}]}]
                await publisher.send_json({**envelope, "last": True, "chunk": json.dumps(page)})
            await publisher.send_json({**envelope, "invalidate": True, "delta": True})
            request = await publisher.receive_json(timeout=5)
            self.assertEqual(request["request"], {"op": "sync", "since": 1})
            delta = {"op": "delta", "base": 1, "seq": 2, "upsert": [], "remove": [key["uuid"]]}
            await publisher.send_json({**envelope, "last": True, "chunk": json.dumps(delta)})
            packed = {**key, "uuid": "Compendium.world.guide.Item.key", "parent": "Gear"}
            for reused in (False, True):
                request = await publisher.receive_json(timeout=5)
                self.assertEqual(request["request"].get("revision"), "d" * 64 if reused else None)
                index = {"op": "pack", "pack": "world.guide", "revision": "d" * 64,
                         "docs": [] if reused else [packed], "unchanged": reused, "truncated": False}
                await publisher.send_json({**envelope, "last": True, "chunk": json.dumps(index)})
            await publisher.send_json({**envelope, "invalidate": True})
            await asyncio.sleep(0.25)
            await publisher.close()
            self.assertEqual(await asyncio.wait_for(process.wait(), 10), 0)
        finally:
            if process.returncode is None:
                process.kill()
                await process.wait()
            await publisher.close()
            await gm.close()

    async def test_desktop(self):
        gm = await self.roster()
        publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
        self.assertTrue((await publisher.receive_json(timeout=2))["ready"])
        process = await asyncio.create_subprocess_exec(
            desktop_tests, "--exact", "foundry::tests::relay_tls", "--ignored",
            cwd=ROOT, env=dict(os.environ, CN_TEST_PORT=str(self.client.server.port),
                              CN_TEST_CERT=str(self.cert)))
        try:
            subscription = await publisher.receive_json(timeout=120)
            self.assertTrue(subscription["listening"])
            event = dict(test_server.EVENT)
            # This fixture can also run against a pre-colour companion checkout.
            if subscription.get("dieStyle") == 1:
                event.update(d20=11, dieStyle={"body": 0x335577, "label": 0xffffff})
            if subscription.get("dice") == 1:
                event.update(d20=11, dice={"faces": [{"sides": 20, "value": 4, "state": "rerolled"},
                                                    {"sides": 20, "value": 11, "state": "kept"}]})
            await publisher.send_json({"kind": "chat", "id": "filtered", "user": "Player", "text": "Excluded"})
            for _ in range(2):
                await publisher.send_json(event)
            # A lost publisher disconnects the desktop. A replacement should
            # receive a subscription automatically, with deduplication intact.
            await publisher.close()
            publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
            self.assertTrue((await publisher.receive_json(timeout=2))["ready"])
            self.assertTrue((await publisher.receive_json(timeout=8))["listening"])
            await publisher.send_json(event)
            await publisher.send_json({"kind": "round", "id": "round2", "user": "Encounter", "text": "Round 2"})
            self.assertEqual(await asyncio.wait_for(process.wait(), 12), 0)
        finally:
            if process.returncode is None:
                process.kill()
                await process.wait()
            await publisher.close()
            await gm.close()


if __name__ == "__main__":
    unittest.main()
