"""Exercise the real desktop sync client against a disposable PWQ Server."""
import os
from pathlib import Path
import subprocess
import tempfile

from accounts import api
from media import run


def exercise(base, password):
    credentials = dict(username="admin", password=password)
    device = api(base, "/native/password", body=dict(credentials, platform="desktop"))["token"]
    # Never run the desktop worker with the privileged browser fixture.
    api(base, "/devices", device, status=403)
    workspace = api(base, "/workspaces", device)[0]["id"]
    browser = api(base, "/login", body=credentials)["token"]
    with tempfile.TemporaryDirectory() as home:
        def save(name, token):
            path = Path(home) / name
            with path.open("x") as handle:
                path.chmod(0o600)
                handle.write(token)
            return str(path)

        env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=home, PWQ_TEST_URL=base,
                   PWQ_TEST_WORKSPACE=workspace, PWQ_TEST_TOKEN_FILE=save("device", device),
                   PWQ_TEST_BROWSER_TOKEN_FILE=save("browser", browser),
                   PWQ_TEST_MICROPHONE_ROOM="1", PWQ_TEST_REVOKE_DISPOSABLE_LOGIN="1")
        subprocess.run(["cargo", "test", "--locked", "-p", "power-word-quill",
                        "server::tests::hosted_sync_roundtrip", "--", "--ignored", "--exact"],
                       check=True, env=env)


if __name__ == "__main__":
    run(exercise)
