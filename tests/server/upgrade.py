"""Interrupt startup inside a migration and retry with two real PWQ processes."""
import contextlib
import json
from pathlib import Path
import subprocess
import time
import urllib.error
import urllib.request

from accounts import api
from integrity import exercise_integrity
from media import database, server, uid
from operations import confirm, provision, run, sql


@contextlib.contextmanager
def replica(env):
    with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as process:
        try:
            yield process
        finally:
            process.terminate()
            process.wait(timeout=10)


def until(predicate):
    deadline = time.monotonic() + 15
    while not predicate():
        assert time.monotonic() < deadline, "Timed out waiting for the migration barrier"
        time.sleep(0.05)


def commands(env):
    def sql(query):
        return subprocess.check_output(["psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
                                        env["PWQ_DATABASE_URL"], "-c", query],
                                       text=True, timeout=15).strip()

    def run(*args, success=True):
        result = subprocess.run(["quill_server", *args], env=env, capture_output=True,
                                text=True, timeout=15)
        assert (result.returncode == 0) == success, result.stderr
        if success:
            return json.loads(result.stdout)

    target = sorted(int(p.name.split("_")[0]) for p in Path("crates/quill_server/migrations").glob("*.sql"))
    inspect = ("--check-schema",)
    upgrade = ("--migrate-only", "--confirm-database", "postgres")
    initial = run(*inspect)
    assert initial == dict(installed=None, target=target[-1], current=False, pending=target)
    run("--migrate-only", success=False)
    run("--migrate-only", "--confirm-database", "other", success=False)
    assert sql("SELECT to_regclass('schema_versions') IS NULL") == "t"
    current = dict(installed=target[-1], target=target[-1], current=True, pending=[])
    assert run(*upgrade) == run(*inspect) == run(*upgrade) == current
    assert sql("SELECT count(*) FROM users") == "0"
    assert sql("SELECT count(*) FROM workspaces") == "0"
    sql("INSERT INTO schema_versions VALUES (99999)")
    run(*inspect, success=False)
    run(*upgrade, success=False)
    sql("DELETE FROM schema_versions WHERE version IN (99999, 2)")
    run(*inspect, success=False)
    run(*upgrade, success=False)
    assert sql("SELECT count(*) FROM schema_versions WHERE version=2") == "0"
    print("Schema preflight, confirmed migration and incompatible history checks passed")


def exercise(env):
    psql = ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"]]

    def sql(query):
        return subprocess.check_output([*psql, "-c", query], text=True, timeout=15).strip()

    # Construct the previous schema from the actual migration scripts.
    sql("CREATE TABLE schema_versions(version int PRIMARY KEY)")
    scripts = sorted(Path("crates/quill_server/migrations").glob("*.sql"))
    versions = [int(path.name.split("_")[0]) for path in scripts]
    for version, path in zip(versions, scripts):
        if version <= 7:
            sql(path.read_text() + f"\nINSERT INTO schema_versions VALUES ({version})")
    sql("INSERT INTO workspaces VALUES (gen_random_uuid(), 'Before restart')")

    # Block the ALTER TABLE in migration 9 after its schema marker was inserted
    # in the ongoing transaction. Terminate only the disposable test process.
    with subprocess.Popen(psql, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as holder:
        try:
            holder.stdin.write("BEGIN; LOCK inference_jobs IN ACCESS SHARE MODE; SELECT 1;\n")
            holder.stdin.flush()
            assert holder.stdout.readline().strip() == "1"
            with replica(env) as interrupted:
                until(lambda: sql("""SELECT count(*) FROM pg_locks WHERE NOT granted
                    AND relation='inference_jobs'::regclass AND mode='AccessExclusiveLock'""") == "1")
                interrupted.terminate()
                interrupted.wait(timeout=10)
        finally:
            holder.stdin.close()
            holder.wait(timeout=10)
    until(lambda: sql("SELECT count(*) FROM pg_locks WHERE locktype='advisory'") == "0")
    assert sql("SELECT max(version) FROM schema_versions") == "7"
    assert sql("""SELECT count(*) FROM information_schema.columns
        WHERE table_name='inference_jobs' AND column_name='speech'""") == "0"

    # The next rollout can start multiple replicas without duplicating
    # migration effects or creating another bootstrap administrator.
    with replica(env) as first, replica(env) as second:
        for host in [first, second]:
            address = host.stdout.readline().strip().split()[-1]
            assert address.startswith("127.0.0.1:")
            with urllib.request.urlopen("http://" + address + "/ready", timeout=10) as probe:
                assert probe.status == 204
        installed = sql("SELECT version FROM schema_versions ORDER BY version")
        assert [int(version) for version in installed.splitlines()] == versions
        assert sql("SELECT count(*) FROM workspaces WHERE name='Before restart'") == "1"
        assert sql("SELECT count(*) FROM users WHERE username='admin'") == "1"
        assert sql("SELECT count(*) FROM recording_limits WHERE operator_limit IS NULL") == "2"
        assert sql("SELECT count(*) FROM inference_jobs WHERE speech IS NOT NULL") == "0"
    print("Interrupted upgrade rolled back and concurrent startup preserved the existing workspace")


def split_roles(env):
    def reject(mode):
        result = subprocess.run(["quill_server"], env=dict(env, PWQ_SCHEMA_MODE=mode),
                                capture_output=True, timeout=10)
        assert result.returncode != 0 and not result.stdout

    reject("verfy")
    reject("verify")
    assert sql(env, "SELECT to_regclass('schema_versions') IS NULL") == "t"
    run(env, "--migrate-only", *confirm)
    reject("verify")
    assert sql(env, "SELECT count(*) FROM users") == "0"
    workspace = uid()
    password = env["PWQ_ADMIN_PASSWORD"]
    run(env, *provision, body=dict(workspace_id=workspace, name="Synthetic port", owner="crew",
                                    password=password, recording_limit=None))
    sql(env, """
        CREATE ROLE pwq_runtime LOGIN;
        GRANT USAGE ON SCHEMA public TO pwq_runtime;
        GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO pwq_runtime;
        GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO pwq_runtime;
        REVOKE INSERT,UPDATE,DELETE ON schema_versions, media_probe, recording_default, recording_limits FROM pwq_runtime;
        GRANT EXECUTE ON FUNCTION initial_recording_limit() TO pwq_runtime;
        GRANT INSERT(workspace_id, owner_limit), UPDATE(owner_limit) ON recording_limits TO pwq_runtime;
        REVOKE UPDATE,DELETE ON workspace_audit,game_notices FROM pwq_runtime;
    """)
    runtime = dict(env, PWQ_SCHEMA_MODE="verify",
                   PWQ_DATABASE_URL=env["PWQ_DATABASE_URL"].replace("test@", "pwq_runtime@"))
    del runtime["PWQ_ADMIN_PASSWORD"]
    assert sql(runtime, "SELECT current_user") == "pwq_runtime"
    assert sql(runtime, "SELECT has_table_privilege('game_notices','INSERT')") == "t"
    assert sql(runtime, "SELECT has_table_privilege('game_notices','UPDATE,DELETE,TRUNCATE')") == "f"
    assert sql(runtime, "SELECT has_table_privilege('schema_versions','UPDATE')") == "f"
    report = sql(runtime, (Path(__file__).resolve().parents[2]/"scripts/postgres-health.sql").read_text())
    assert len([line for line in report.splitlines() if "|" in line]) >= 3
    assert sql(runtime, "SELECT has_schema_privilege('public','CREATE')") == "f"
    assert sql(runtime, "SELECT has_column_privilege('recording_limits','operator_limit','UPDATE')") == "f"
    assert sql(runtime, "SELECT has_table_privilege('workspace_audit','DELETE')") == "f"
    assert sql(runtime, "SELECT has_table_privilege('recording_default','UPDATE')") == "f"
    run(env, "--set-default-recording-limit", "128", "--if-current", "unlimited", *confirm)
    with server(runtime) as host:
        login = api(host, "/login", body=dict(username="crew", password=password))
        # Exercise owner appointments, native leases and draft provenance as
        # the restricted runtime after the operator migrated the database.
        cid = api(host, "/workspaces/"+workspace+"/campaigns", login["token"], dict(name="Tide"))["id"]
        campaign = "/workspaces/"+workspace+"/campaigns/"+cid
        api(host, campaign+"/owner-gm", login["token"], dict(enabled=True,expected=False,confirmation="GM"), "PUT",204)
        device = api(host,"/devices",login["token"],dict(label="Foreground"))["token"]
        lease = api(host,"/native/wizard",device,dict(username="crew",password=password))["token"]
        assert api(host,campaign+"/wizard",lease)["drafts"] == []
        api(host,"/native/wizard",lease,method="DELETE",status=204)
        api(host,campaign+"/owner-gm",login["token"],dict(enabled=False,expected=True,confirmation="GM"),"PUT",204)
        assert api(host,campaign+"/wizard",device)["catalogue"]["available"]
        new = api(host, "/workspaces", login["token"], dict(name="Second workspace"))
        assert new["operator_limit"] == 128
        usage = "/workspaces/" + workspace + "/usage"
        api(host, usage, login["token"], dict(expected=None, bytes=1024), "PUT", 204)
        assert api(host, usage, login["token"])["effective_limit"] == 1024

        def check(path, code):
            try:
                with urllib.request.urlopen(host + path, timeout=5) as reply:
                    assert reply.status == code
            except urllib.error.HTTPError as error:
                assert error.code == code
        check("/ready", 204)
        # Simulate a writer switch with an incompatible migration history.
        sql(env, "INSERT INTO schema_versions VALUES (99999)")
        check("/ready", 503)
        check("/health", 204)
        sql(env, "DELETE FROM schema_versions WHERE version=99999")
        check("/ready", 204)
    print("Restricted runtime, separate operator credentials and readiness on marker drift passed")


if __name__ == "__main__":
    with database() as instance:
        exercise_integrity(instance)
    with database() as instance:
        commands(instance)
    with database() as instance:
        split_roles(instance)
    with database() as instance:
        exercise(instance)
