"""Run the two-node fixture only against the disposable database from media.run."""
from concurrent.futures import ThreadPoolExecutor
import json
import pathlib
import subprocess
from tempfile import TemporaryFile
import time
import urllib.error
import urllib.request

from media import run, uid


def probe(url):
    try:
        with urllib.request.urlopen(url, timeout=4) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def exercise_busy_listener(inputs, pg):
    # Reload only this disposable Unix-socket database. Unlike the process
    # restart below, a read-only transition can keep existing sessions alive.
    config = pg / "postgresql.conf"
    original = config.read_bytes()
    control = ["pg_ctl", "-D", pg, "reload"]
    with subprocess.Popen(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", inputs["database"]],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as sender:
        try:
            sender.stdin.write("SET default_transaction_read_only = off; SELECT 1;\n")
            sender.stdin.flush()
            assert sender.stdout.readline().strip() == "1"
            config.write_bytes(original + b"\ndefault_transaction_read_only = on\n")
            subprocess.run(control, check=True)
            deadline = time.monotonic() + 32
            while True:
                # Change hints for unrelated synthetic accounts must not postpone
                # the health check on either dedicated LISTEN connection.
                sender.stdin.write(f"SELECT pg_notify('pwq_changes_v1','a:{uid()}');\n")
                sender.stdin.flush()
                assert sender.stdout.readline() == "\n"
                with urllib.request.urlopen(inputs["monitor"] + "/metrics", timeout=3) as response:
                    if b"pwq_event_listener_up 0" in response.read().splitlines():
                        break
                assert time.monotonic() < deadline, "Active listener missed read-only transition"
                time.sleep(0.25)
            assert probe(inputs["second"] + "/health") == 204
            assert probe(inputs["second"] + "/ready") == 503
        finally:
            config.write_bytes(original)
            subprocess.run(control, check=True)
            sender.stdin.close()
            sender.wait(timeout=5)
    deadline = time.monotonic() + 30
    for host in [inputs["first"], inputs["second"]]:
        while probe(host + "/ready") != 204:
            assert time.monotonic() < deadline, "replica did not rejoin the writer"
            time.sleep(0.2)
    print("Change listeners detected a reachable read-only database under continuous traffic")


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


def drain_during_probe(inputs, host):
    # Block a readiness query until this process starts draining. The original
    # probe must return 503 too, even though the schema itself was healthy.
    command = ["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", inputs["database"]]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as lock, ThreadPoolExecutor(1) as executor:
        def sql(statement):
            lock.stdin.write(statement + ";\n")
            lock.stdin.flush()
            return lock.stdout.readline().strip()
        try:
            assert sql("BEGIN; LOCK TABLE schema_versions IN ACCESS EXCLUSIVE MODE; SELECT 1") == "1"
            inflight = executor.submit(probe, inputs["second"] + "/ready")
            deadline = time.monotonic() + 1.5
            while sql("SELECT EXISTS(SELECT FROM pg_locks WHERE relation='schema_versions'::regclass"
                      " AND NOT granted AND mode='AccessShareLock')") != "t":
                assert time.monotonic() < deadline, "Readiness probe was not blocked"
                time.sleep(0.01)
            host.terminate()
            while True:
                with urllib.request.urlopen(inputs["monitor"] + "/metrics", timeout=1) as response:
                    if b"pwq_draining 1" in response.read().splitlines():
                        break
                assert time.monotonic() < deadline, "Drain did not start"
                time.sleep(0.01)
            assert sql("COMMIT; SELECT 1") == "1"
            assert inflight.result(timeout=3) == 503, "Old probe passed after drain began"
        finally:
            lock.stdin.close()
            lock.wait(timeout=5)


def verify_events(log):
    # Require an exact allowlist for the operational messages, including
    # recovery and drain. No raw error, ID, URL or connection string here.
    log.seek(0)
    events = []
    for line in log:
        entry = json.loads(line)
        if entry["event"] == "pwq_media_failure":
            assert entry == {"event": "pwq_media_failure", "operation": "read", "count": 1}
            continue
        assert set(entry) == {"event", "component", "status"} and entry["event"] == "pwq_replica"
        events.append((entry["component"], entry["status"]))
    expected = {("listener", "connected"), ("listener", "disconnected"),
                ("readiness", "listener"), ("readiness", "ready"), ("readiness", "drain"),
                ("lifecycle", "draining"), ("lifecycle", "stopped")}
    assert expected <= set(events) <= expected | {("readiness", "database")}
    assert events.count(("readiness", "drain")) == 1
    assert events[-1] == ("lifecycle", "stopped")


def test(first, password, env):
    env.update(PWQ_METRICS_LISTEN="127.0.0.1:0", PWQ_DB_MAX_CONNECTIONS="4", PWQ_DRAIN_SECONDS="3")
    with TemporaryFile(mode="w+t") as log, subprocess.Popen(
            ["quill_server"], env=env, stdout=subprocess.PIPE, stderr=log, text=True) as host:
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
            pg = pathlib.Path(env["PWQ_MEDIA_DIR"]).parent / "postgres"
            exercise_busy_listener(inputs, pg)
            exercise_outage(first, inputs["second"], pg)
            # Mark this backend unavailable before closing its listener.
            drain = pathlib.Path(__file__).with_name("drain.mjs")
            with subprocess.Popen(["node", drain], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  text=True) as client:
                try:
                    client.stdin.write(json.dumps(inputs))
                    client.stdin.close()
                    assert client.stdout.readline().strip() == "subscribed"
                    drain_during_probe(inputs, host)
                    assert client.wait(timeout=15) == 0
                    assert host.wait(timeout=15) == 0
                    verify_events(log)
                finally:
                    client.terminate()
        finally:
            host.terminate()


if __name__ == "__main__":
    run(test, storage={})
