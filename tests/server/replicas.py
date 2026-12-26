"""Run the two-node fixture only against the disposable database from media.run."""
import json
import pathlib
import subprocess
import time
import urllib.error
import urllib.request

from media import run


def probe(url):
    try:
        with urllib.request.urlopen(url, timeout=4) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def exercise_outage(first, second, pg):
    # Restart only the private socket-only cluster created by media.run.
    control = ["pg_ctl", "-D", pg]
    subprocess.run([*control, "stop", "-m", "fast"], check=True)
    try:
        for host in [first, second]:
            assert probe(host + "/health") == 204
            assert probe(host + "/ready") == 503
    finally:
        subprocess.run([*control, "-l", pg / "log", "-o",
                        f"-c listen_addresses='' -k '{pg.parent}'", "start"], check=True)
    deadline = time.monotonic() + 30
    for host in [first, second]:
        while probe(host + "/ready") != 204:
            assert time.monotonic() < deadline, "replica failed to recover"
            time.sleep(0.2)
    print("Both server processes recovered after restarting PostgreSQL")


def test(first, password, env):
    env.update(PWQ_METRICS_LISTEN="127.0.0.1:0", PWQ_DB_MAX_CONNECTIONS="4", PWQ_DRAIN_SECONDS="3")
    with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as host:
        try:
            address = host.stdout.readline().strip().split()[-1]
            assert address.startswith("127.0.0.1:")
            monitor = host.stdout.readline().strip().split()[-1]
            assert monitor.startswith("127.0.0.1:")
            inputs = dict(first=first, second="http://" + address, password=password,
                          monitor="http://" + monitor, media=env["PWQ_MEDIA_DIR"],
                          database=env["PWQ_DATABASE_URL"])
            script = pathlib.Path(__file__).with_name("replicas.mjs")
            subprocess.run(["node", script], input=json.dumps(inputs), text=True, check=True,
                           timeout=45)
            exercise_outage(first, inputs["second"], pathlib.Path(env["PWQ_MEDIA_DIR"]).parent / "postgres")
            # Mark this backend unavailable before closing its listener.
            drain = pathlib.Path(__file__).with_name("drain.mjs")
            with subprocess.Popen(["node", drain], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  text=True) as client:
                try:
                    client.stdin.write(json.dumps(inputs))
                    client.stdin.close()
                    assert client.stdout.readline().strip() == "subscribed"
                    host.terminate()
                    assert client.wait(timeout=15) == 0
                    assert host.wait(timeout=15) == 0
                finally:
                    client.terminate()
        finally:
            host.terminate()


if __name__ == "__main__":
    run(test, storage={})
