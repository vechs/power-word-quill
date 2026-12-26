"""Optional integration test against the separate FoundryVTT checkout."""
import asyncio
import json
import os
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(os.environ.get("PWQ_CONNECTOR_DIR", ROOT / "FoundryVTT")) / "relay"))
import test_server


class Desktop(test_server.Session):
    async def test_library(self):
        gm = await self.roster()
        publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
        self.assertEqual((await publisher.receive_json(timeout=2))["library"], 2)
        await publisher.send_json({"library": 2, "enable": True})
        process = await asyncio.create_subprocess_exec(
            "cargo", "test", "--locked", "-p", "quill_core",
            "--target-dir", os.environ.get("CARGO_TARGET_DIR", ".build/gpui-desktop"),
            "foundry::library::tests::library_tls", "--", "--ignored",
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
            "cargo", "test", "--locked", "-p", "quill_core",
            "--target-dir", os.environ.get("CARGO_TARGET_DIR", ".build/gpui-desktop"), "foundry::tests::relay_tls", "--", "--ignored",
            cwd=ROOT, env=dict(os.environ, CN_TEST_PORT=str(self.client.server.port),
                              CN_TEST_CERT=str(self.cert)))
        try:
            self.assertTrue((await publisher.receive_json(timeout=120))["listening"])
            await publisher.send_json({"kind": "chat", "id": "filtered", "user": "Player", "text": "Excluded"})
            for _ in range(2):
                await publisher.send_json(test_server.EVENT)
            # A lost publisher disconnects the desktop. A replacement should
            # receive a subscription automatically, with deduplication intact.
            await publisher.close()
            publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
            self.assertTrue((await publisher.receive_json(timeout=2))["ready"])
            self.assertTrue((await publisher.receive_json(timeout=8))["listening"])
            await publisher.send_json(test_server.EVENT)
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
