"""Exercise the real desktop sync client against a disposable PWQ Server."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import urllib.request

from media import run


def exercise(base, password):
    api = base + "/api/v1"
    body = json.dumps({"username": "admin", "password": password}).encode()
    request = urllib.request.Request(api + "/login", data=body,
                                     headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=15) as response:
        token = json.load(response)["token"]
    request = urllib.request.Request(api + "/workspaces",
                                     headers={"Authorization": "Bearer " + token})
    with urllib.request.urlopen(request, timeout=15) as response:
        workspace = json.load(response)[0]["id"]
    with tempfile.TemporaryDirectory() as home:
        path = Path(home) / "device"
        with path.open("x") as handle:
            path.chmod(0o600)
            handle.write(token)
        env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=home, PWQ_TEST_URL=base,
                   PWQ_TEST_WORKSPACE=workspace, PWQ_TEST_TOKEN_FILE=str(path),
                   PWQ_TEST_MICROPHONE_ROOM="1", PWQ_TEST_REVOKE_DISPOSABLE_LOGIN="1")
        subprocess.run(["cargo", "test", "--locked", "-p", "power-word-quill",
                        "server::tests::hosted_sync_roundtrip", "--", "--ignored", "--exact"],
                       check=True, env=env)


if __name__ == "__main__":
    run(exercise)
