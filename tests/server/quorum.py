"""Check the PWQ three-instance PostgreSQL durability policy with local sockets."""
import os
from pathlib import Path
import subprocess
import tempfile

from failover import cluster
from physical_failover import caught_up, command, sql, wait


def exercise(primary, a, b, env):
    def expect_peers(n):
        check = "SELECT count(*) FROM pg_stat_replication WHERE state='streaming' AND sync_state='quorum'"
        wait(lambda: sql(primary, check) == str(n), f"{n} synchronous candidates")

    assert sql(primary, "SHOW synchronous_commit") == "on"
    sql(primary, "ALTER SYSTEM SET synchronous_standby_names='ANY 1 (*)'")
    sql(primary, "SELECT pg_reload_conf()")
    expect_peers(2)
    sql(primary, "CREATE TABLE receipt (id bigint PRIMARY KEY)")
    sql(primary, "INSERT INTO receipt VALUES (1)")
    count = "SELECT count(*) FROM receipt"
    for peer in (a, b):
        caught_up(primary, peer)
        assert sql(peer, count) == "1"

    command("pg_ctl", "-D", a / "data", "stop", "-m", "fast")
    expect_peers(1)
    sql(b, "SELECT pg_wal_replay_pause()")
    wait(lambda: sql(b, "SELECT pg_get_wal_replay_pause_state()") == "paused", "pause")
    # The only remaining peer can flush the WAL without making it visible.
    sql(primary, "INSERT INTO receipt VALUES (2)")
    assert sql(primary, count) == "2" and sql(b, count) == "1"
    sql(b, "SELECT pg_wal_replay_resume()")
    caught_up(primary, b)
    assert sql(b, count) == "2"

    command("pg_ctl", "-D", b / "data", "stop", "-m", "fast")
    expect_peers(0)
    command_args = ["psql", "-XAtqw", "-h", primary, "-U", "test", "-d", "postgres",
                    "-v", "ON_ERROR_STOP=1", "-c", "INSERT INTO receipt VALUES (3)"]
    check = """SELECT count(*) FROM pg_stat_activity
               WHERE application_name='quorum-test' AND wait_event='SyncRep'"""
    with subprocess.Popen(command_args, env=dict(env, PGAPPNAME="quorum-test"),
                          stderr=subprocess.PIPE) as abandoned:
        try:
            wait(lambda: sql(primary, check) == "1", "awaiting cancellation", 10)
            assert sql(primary, count) == "2"
            # Cancelling the *wait* cannot undo the primary's local commit.
            assert sql(primary, "SELECT pg_cancel_backend(pid) FROM pg_stat_activity "
                       "WHERE application_name='quorum-test' AND wait_event='SyncRep'") == "t"
            abandoned.communicate(timeout=10)
            assert sql(primary, count) == "3"
        finally:
            if abandoned.poll() is None:
                abandoned.terminate()
    command_args[-1] = "INSERT INTO receipt VALUES (4)"
    with subprocess.Popen(command_args, env=dict(env, PGAPPNAME="quorum-test")) as pending:
        try:
            wait(lambda: sql(primary, check) == "1", "waiting for synchronous replication", 10)
            # The acknowledgement is still pending. Retry by receipt after recovery.
            assert pending.poll() is None and sql(primary, count) == "3"
            command("pg_ctl", "-D", a / "data", "-l", a / "log", "-o",
                    f"-c listen_addresses='' -c wal_level=replica -k '{a}'", "start")
            expect_peers(1)
            assert pending.wait(timeout=10) == 0
        finally:
            if pending.poll() is None:
                pending.terminate()
    caught_up(primary, a)
    assert sql(a, count) == "4"
    assert sql(primary, "SHOW synchronous_standby_names") == "ANY 1 (*)"
    print("One standby loss allowed writes, losing both blocked acknowledgement until recovery")


def main():
    if not __debug__:
        raise RuntimeError("Run quorum checks with assertions enabled")
    env = {k: v for k, v in os.environ.items() if not k.startswith(("PWQ_", "PG", "AWS_"))}
    with tempfile.TemporaryDirectory(dir="/tmp") as folder:
        primary, a, b = (Path(folder) / name for name in ("primary", "a", "b"))
        with cluster(primary, env), cluster(a, env, source=primary), cluster(b, env, source=primary):
            exercise(primary, a, b, env)


if __name__ == "__main__":
    main()
