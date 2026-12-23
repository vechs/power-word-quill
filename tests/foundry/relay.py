"""Optional integration test against the separate FoundryVTT checkout."""
import asyncio
import os
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "FoundryVTT" / "relay"))
import test_server


class Desktop(test_server.Session):
    async def test_desktop(self):
        gm = await self.roster()
        publisher = await self.connect(await self.ticket("player", "a", test_server.ONE))
        self.assertTrue((await publisher.receive_json(timeout=2))["ready"])
        process = await asyncio.create_subprocess_exec(
            "cargo", "test", "--locked", "--manifest-path", "crates/quill_core/Cargo.toml",
            "--target-dir", ".build/rust", "foundry::tests::relay_tls", "--", "--ignored",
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
            await gm.close()


if __name__ == "__main__":
    unittest.main()
