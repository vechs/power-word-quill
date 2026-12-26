"""Run the two-node fixture only against the disposable database from media.run."""
import json
import pathlib
import subprocess

from media import run


def test(first, password, env):
    with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as host:
        try:
            address = host.stdout.readline().strip().split()[-1]
            assert address.startswith("127.0.0.1:")
            inputs = dict(first=first, second="http://" + address, password=password,
                          database=env["PWQ_DATABASE_URL"])
            script = pathlib.Path(__file__).with_name("replicas.mjs")
            subprocess.run(["node", script], input=json.dumps(inputs), text=True, check=True,
                           timeout=45)
        finally:
            host.terminate()


if __name__ == "__main__":
    run(test, storage={})
