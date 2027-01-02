"""Run before accepting catalogue updates. All artifacts are temporary and synthetic."""
import gzip
import json
from pathlib import Path
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import unittest

import oci

CHECKER = Path(sys.argv.pop(1)).resolve()
ROOT = Path(__file__).parent
PACKAGES = json.loads((ROOT / "packages.json").read_text(encoding="utf-8"))


class Submissions(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "test"
        self.pin = oci.package(PACKAGES[0], self.root)
        self.blobs = self.root / "blobs/sha256"

    def alter(self, index, transform, media=oci.TAR):
        # Recompute the descriptors so the content check, not a digest mismatch,
        # rejects an untrusted publisher's otherwise well-formed artifact.
        doc = self.root / "index.json"
        listing = oci.decode(doc.read_bytes())
        current = listing["manifests"][0]
        path = self.blobs / current["digest"][7:]
        manifest = oci.decode(path.read_bytes())
        desc = manifest["layers"][index]

        def replace(ref, value):
            (self.blobs / ref["digest"][7:]).unlink()
            ref.update(digest=oci.digest(value), size=len(value))
            (self.blobs / ref["digest"][7:]).write_bytes(value)
        desc.update(mediaType=media)
        replace(desc, transform((self.blobs / desc["digest"][7:]).read_bytes()))
        replace(current, oci.encode(manifest))
        doc.write_bytes(oci.encode(listing))
        self.pin = current["digest"]

    def test_every_catalogue_item_round_trips_through_native_validator(self):
        subprocess.run([CHECKER, ROOT / "index.json"], check=True)
        for item in PACKAGES:
            with TemporaryDirectory() as tmp:
                path = Path(tmp) / "oci"
                pin = oci.package(item, path)
                self.assertEqual(oci.admit(path, pin, CHECKER), item | {"official": False})

    def test_no_unchecked_file(self):
        (self.blobs / ("f"*64)).write_bytes(b"unlisted data")
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_digest(self):
        with self.assertRaises(ValueError):
            oci.inspect(self.root, "sha256:" + "0"*64)
        (self.blobs / self.pin[7:]).write_bytes(b"{}")
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_symlink(self):
        path = self.blobs / self.pin[7:]
        dest = self.root.parent / "elsewhere"
        path.rename(dest)
        path.symlink_to(dest)
        with self.assertRaises(OSError):
            oci.inspect(self.root, self.pin)

    def test_no_binary_even_in_first_layer(self):
        self.alter(0, lambda raw: raw[:512] + b"\x7fELF" + raw[516:])
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_hidden_entry_after_end(self):
        self.alter(1, lambda raw: raw + oci.layer(".wh.metadata.json", {}))
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_hidden_executable(self):
        def change(raw):
            info = tarfile.TarInfo.frombuf(raw[:512], "ascii", "strict")
            info.mode = 0o755
            return info.tobuf(tarfile.USTAR_FORMAT) + raw[512:]
        self.alter(1, change)
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_traversal(self):
        self.alter(1, lambda _: oci.layer("../ui.json", {"pages": []}))
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_compressed_layers_rejected(self):
        self.alter(0, gzip.compress, oci.TAR + "+gzip")
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_executable_blob(self):
        (self.blobs / self.pin[7:]).chmod(0o755)
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_decompression_limit(self):
        self.alter(1, lambda _: gzip.compress(bytes(4*oci.LIMIT)), oci.TAR + "+gzip")
        with self.assertRaises(ValueError):
            oci.inspect(self.root, self.pin)

    def test_unknown_control_rejected_in_native_reader(self):
        def change(_):
            item = PACKAGES[0]["pages"][0] | {"script": "not permitted"}
            return oci.layer("ui.json", {"pages": [item]})
        self.alter(1, change)
        with self.assertRaises(subprocess.CalledProcessError):
            oci.admit(self.root, self.pin, CHECKER)


if __name__ == "__main__":
    unittest.main()
