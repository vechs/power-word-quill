"""Run the published offline backup commands on a synthetic ZIP in isolation."""
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile


def main():
    root = Path(__file__).resolve().parents[2]
    guide = (root / "docs/server/privacy.md").read_text()
    examples = re.findall(r"```sh\n(.*?)\n```", guide, re.S)
    assert len(examples) == 3
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        with zipfile.ZipFile(folder / "session.zip", "w") as archive:
            archive.writestr("synthetic.jsonl", '{"seq":1,"text":"Test"}\n')
        # Keep commands explicit. Documentation is never evaluated as shell.
        def run(args):
            subprocess.run(args, cwd=folder, check=True, capture_output=True)

        def command(line):
            assert any(line in block.splitlines() for block in examples)
            return line.split()

        run(command("age-keygen -o recovery.key"))
        assert not (folder / "recovery.key").stat().st_mode & 0o077
        public = command("age-keygen -y recovery.key > recipient.txt")
        with (folder / "recipient.txt").open("xb") as recipient:
            subprocess.run(public[:3], cwd=folder, check=True, stdout=recipient)
        key = folder / "recovery.key"
        offline = folder / "offline"
        key.rename(offline)
        run(command("age -R recipient.txt -o archive.zip.age session.zip"))
        offline.rename(key)
        run(command("age --decrypt -i recovery.key -o verified.zip archive.zip.age"))
        run(command("cmp session.zip verified.zip"))
        with zipfile.ZipFile(folder / "verified.zip") as restored:
            assert restored.testzip() is None
            assert restored.namelist() == ["synthetic.jsonl"]
    print("Verified an offline, recipient-only backup and recovery of a synthetic ZIP.")


if __name__ == "__main__":
    main()
