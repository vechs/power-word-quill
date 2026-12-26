"""Interrupt startup inside a migration and retry with two real PWQ processes."""
import contextlib
from pathlib import Path
import subprocess
import time
import urllib.request

from media import database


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
        assert sql("SELECT count(*) FROM inference_jobs WHERE speech IS NOT NULL") == "0"
    print("Interrupted upgrade rolled back and concurrent startup preserved the existing workspace")


if __name__ == "__main__":
    with database() as instance:
        exercise(instance)
