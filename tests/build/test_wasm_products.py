"""Exercise cache invalidation and recovery without a Rust toolchain."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/wasm_products.py"


class WasmProducts(unittest.TestCase):
    def setUp(self):
        sandbox = TemporaryDirectory()
        self.addCleanup(sandbox.cleanup)
        self.root = Path(sandbox.name)
        self.bindgen = self.root / "wasm-bindgen"
        self.bindgen.write_text("""#!/bin/bash
set -eu
if [[ $1 == --version ]]; then echo wasm-bindgen 0.2.130; exit; fi
echo bindgen >> calls
while [[ $1 != --out-dir ]]; do shift; done
name=$(basename "$3" .wasm)
echo javascript > "$2/$name.js"
cp "$3" "$2/${name}_bg.wasm"
""")
        self.bindgen.chmod(0o755)
        self.optimiser = self.root / "wasm-opt"
        self.optimiser.write_text("""#!/bin/bash
set -eu
if [[ $1 == --version ]]; then echo Binaryen; exit; fi
echo optimise >> calls
echo optimised >> "${!#}"
""")
        self.optimiser.chmod(0o755)
        self.source = self.root / "quill_studio.wasm"
        self.source.write_bytes(b"wasm")
        self.out = self.root / "dist/hybrid"
        self.wasm = self.out / "quill_studio_bg.wasm"
        self.cache = self.root / ".build/wasm-products/hybrid.zip"
        self.calls = self.root / "calls"
        self.env = dict(os.environ, PATH=str(self.root) + os.pathsep + os.environ["PATH"],
                        PWQ_CLEAN_BUILD="false")

    def build(self, optimise=True, **env):
        args = [sys.executable, SCRIPT, self.source, self.out]
        if optimise:
            args.append("--optimise")
        subprocess.run(args, check=True, cwd=self.root, env={**self.env, **env},
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    def test_reuses_both_outputs_and_preserves_host_assets(self):
        self.build()
        host = self.out / "portal.js"
        host.write_bytes(b"new host")
        (self.out / "quill_studio.js").unlink()
        self.wasm.write_bytes(b"wrong")
        self.build()
        self.assertEqual(self.calls.read_text(), "bindgen\noptimise\n")
        self.assertEqual(self.wasm.read_bytes(), b"wasmoptimised\n")
        self.assertEqual((self.out / "quill_studio.js").read_bytes(), b"javascript\n")
        self.assertEqual(host.read_bytes(), b"new host")

    def test_input_tool_and_optimisation_changes(self):
        self.build()
        self.source.write_bytes(b"new")
        self.build()
        self.assertEqual(self.wasm.read_bytes(), b"newoptimised\n")
        # The executable can change without a version bump.
        self.optimiser.write_text(self.optimiser.read_text().replace("optimised", "updated"))
        self.build()
        self.assertEqual(self.wasm.read_bytes(), b"newupdated\n")
        self.build(optimise=False)
        self.assertEqual(self.wasm.read_bytes(), b"new")
        self.assertEqual(self.calls.read_text().count("bindgen"), 4)

    def test_corrupt_products_rebuilt_and_cache_repaired(self):
        self.build()
        with ZipFile(self.cache) as archive:
            products = {name: archive.read(name) for name in archive.namelist()}
        products[self.wasm.name] = b"stale"
        with ZipFile(self.cache, "w") as archive:
            for name, content in products.items():
                archive.writestr(name, content)
        self.build()
        self.assertEqual(self.wasm.read_bytes(), b"wasmoptimised\n")
        self.cache.write_bytes(b"truncated")
        self.build()
        self.build()
        self.assertEqual(self.calls.read_text().count("bindgen"), 3)

    def test_editor_skips_optimiser_and_clean_build_bypasses_cache(self):
        self.optimiser.unlink()
        self.source = self.source.rename(self.root / "quill_web.wasm")
        self.build(False, PWQ_CLEAN_BUILD="true")
        self.assertFalse(self.cache.parent.exists())
        self.build(False)
        shutil.rmtree(self.out)
        self.out = self.out.parent / ".editor.random"
        self.build(False)
        self.build(False, PWQ_CLEAN_BUILD="true")
        self.assertEqual(self.calls.read_text(), "bindgen\nbindgen\nbindgen\n")

    def test_failure_leaves_previous_cache_and_dist_intact(self):
        self.build()
        saved = self.cache.read_bytes()
        self.optimiser.write_text(self.optimiser.read_text() + "exit 1\n")
        self.source.write_bytes(b"changed")
        with self.assertRaises(subprocess.CalledProcessError):
            self.build()
        self.assertEqual(self.cache.read_bytes(), saved)
        self.assertEqual(self.wasm.read_bytes(), b"wasmoptimised\n")


if __name__ == "__main__":
    unittest.main()
