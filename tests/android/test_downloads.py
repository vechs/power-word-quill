"""Check Android decoder fallback without external downloads."""

import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest


class Downloads(unittest.TestCase):
    def test_mirror_only_retries_transport_errors(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory)
            script = r'''
set -eu
source scripts/downloads.sh
DOWNLOADS=$1
curl() {
    echo "$6" >> "$DOWNLOADS/requests"
    case "$6" in
        rate-limited) return 22 ;;
        good) printf 'verified' > "$5" ;;
        bad) printf 'damaged' > "$5" ;;
    esac
}
fetch decoder.jar "$2" "$3" "$4"
'''
            digest = hashlib.sha256(b"verified").hexdigest()
            for primary, mirror, status in [
                ("rate-limited", "", 1),
                ("bad", "good", 1),
                ("rate-limited", "bad", 1),
                ("rate-limited", "good", 0),
                ("bad", "bad", 0),  # verified cache hit
            ]:
                result = subprocess.run(
                    ["bash", "-c", script, "test", directory, primary, digest, mirror],
                    cwd=Path(__file__).resolve().parents[2],
                    capture_output=True,
                )
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertEqual((cache / "decoder.jar").exists(), status == 0)
                self.assertFalse(list(cache.glob("*.partial.*")))
            self.assertEqual((cache / "decoder.jar").read_bytes(), b"verified")
            self.assertEqual(
                (cache / "requests").read_text().splitlines(),
                ["rate-limited", "bad", "rate-limited", "bad", "rate-limited", "good"],
            )
