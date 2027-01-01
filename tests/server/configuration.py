"""Run preflight, redaction and live projected volume replacement on a synthetic server."""
import json
from pathlib import Path
import subprocess
import time
from accounts import api
from media import database, server


def project(root, generation, settings):
    directory = root / generation
    directory.mkdir()
    (directory / "config.yaml").write_text(settings)
    staged = root / "staged"
    staged.symlink_to(directory, target_is_directory=True)
    staged.replace(root / "current")


def inspect(program, env):
    result = subprocess.run([program, "--print-config"], check=True, env=env,
                            capture_output=True, text=True)
    assert "DO_NOT_DISCLOSE" not in result.stdout+result.stderr
    return {item["name"]:item for item in json.loads(result.stdout)}


with database() as env:
    root = Path(env["PWQ_MEDIA_DIR"]).parent
    path = root / "current" / "config.yaml"
    env["PWQ_CONFIG_FILE"] = str(path)
    project(root, "start", "security:\n  require_invitation: true\n")
    env["PWQ_ADMIN_PASSWORD"] = "DO_NOT_DISCLOSE_private"
    env["PWQ_ADMIN_PASSWORD_FILE"] = str(root / "admin")
    assert inspect("quill_server", env)["PWQ_ADMIN_PASSWORD"]["source"] == "environment fallback"
    (root / "admin").write_text("DO_NOT_DISCLOSE_mounted")
    assert inspect("quill_server", env)["PWQ_ADMIN_PASSWORD"]["source"] == "secret file"
    subprocess.run(["quill_server","--check-config"],env=env,check=True)
    with server(env) as base:
        assert api(base,"/registration")["require_invitation"]
        project(root, "changed", "security:\n  require_invitation: false\n")
        deadline = time.monotonic()+13
        while api(base,"/registration")["require_invitation"]:
            assert time.monotonic()<deadline
            time.sleep(.25)
        project(root, "malformed", "security: [DO_NOT_DISCLOSE")
        time.sleep(6)
        assert not api(base,"/registration")["require_invitation"]
        result = subprocess.run(["quill_server","--check-config"],env=env,capture_output=True)
        assert result.returncode and b"DO_NOT_DISCLOSE" not in result.stderr
    project(root,"worker","inference:\n  worker:\n    server_url: https://example.org\n    token: worker_DO_NOT_DISCLOSE\n")
    assert inspect("quill_worker",env)["PWQ_WORKER_TOKEN"]["source"] == "yaml"
    subprocess.run(["quill_worker","--check-config"],env=env,check=True)
