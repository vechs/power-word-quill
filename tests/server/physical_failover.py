"""Rehearse physical streaming replication and a fenced promotion on disposable sockets."""
import argparse
import itertools
import json
import os
from pathlib import Path
import secrets
import statistics
import subprocess
import tempfile
import time

from accounts import api
from failover import cluster
from media import server, uid
from replicas import probe


def command(*args):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PG")}
    return subprocess.check_output(args, text=True, env=env, timeout=60).strip()


def sql(node, query):
    return command("psql", "-XAtqw", "-h", node, "-U", "test", "-d", "postgres",
                   "-v", "ON_ERROR_STOP=1", "-c", query)


def wait(check, label, seconds=40):
    start = time.monotonic()
    while not check():
        if time.monotonic() - start > seconds:
            raise TimeoutError(label)
        time.sleep(0.05)
    return round(1000 * (time.monotonic() - start))


def durability(writer, mode):
    peers, level, state = {
        "async": ("", "on", "async"),
        "flush": ("ANY 1 (*)", "on", "quorum"),
        "apply": ("ANY 1 (*)", "remote_apply", "quorum"),
    }[mode]
    sql(writer, f"ALTER SYSTEM SET synchronous_standby_names='{peers}'")
    sql(writer, f"ALTER SYSTEM SET synchronous_commit='{level}'")
    sql(writer, "SELECT pg_reload_conf()")
    wait(lambda: sql(writer, "SELECT sync_state FROM pg_stat_replication") == state
         and sql(writer, "SHOW synchronous_commit") == level, mode)


def caught_up(writer, reader):
    lsn = sql(writer, "SELECT pg_current_wal_flush_lsn()")
    return wait(lambda: sql(reader, f"SELECT pg_last_wal_replay_lsn() >= '{lsn}'") == "t", "catch up")


def exercise(root, primary, standby, hosts, password, args):
    first, second = hosts
    token = api(first, "/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + api(second, "/workspaces", token)[0]["id"]
    phone = api(first, "/devices", token, dict(label="Synthetic"))
    api(second, "/workspaces", phone["token"])
    caught_up(primary, standby)
    sql(standby, "SELECT pg_wal_replay_pause()")
    wait(lambda: sql(standby, "SELECT pg_get_wal_replay_pause_state()") == "paused", "pause")
    api(first, "/devices/" + phone["id"], token, method="DELETE", status=204)
    api(second, "/workspaces", phone["token"], status=401)
    phones = "SELECT count(*) FROM devices WHERE NOT is_login"
    assert sql(primary, phones) == "0" and sql(standby, phones) == "1"
    cid = uid()
    saved = []

    def publish(index, size):
        session = uid()
        body = dict(campaign_id=cid, id=session, campaign="Harbour", name=f"Trial {index}", live=False,
                    revision="1", operation_id=uid(), base=0, references=[], lines=[
                        dict(id=uid(), speaker="Robin", text=f"The ferry left the harbour {n}.",
                             actor=None, tag="ic", time="12:01", notes=[]) for n in range(size)])
        before = time.monotonic()
        receipt = api(hosts[index % 2], workspace + "/publish", token, body, "PUT")
        latency = 1000 * (time.monotonic() - before)
        path = workspace + "/sessions/" + cid + "/" + session
        assert api(hosts[1 - index % 2], path + "?version_only=true", token) == {"version": 1}
        saved.append(path)
        return latency, body, receipt

    _, request, receipt = publish(0, 1)
    count = "SELECT count(*) FROM sessions"
    assert sql(primary, count) == "1" and sql(standby, count) == "0"
    sql(standby, "SELECT pg_wal_replay_resume()")
    print(json.dumps(dict(lag_detected=True, replay_ms=caught_up(primary, standby))), flush=True)
    assert sql(standby, phones) == "0"
    modes = ("async", "flush", "apply") if args.balanced else ("async", "apply")
    samples = {mode: [] for mode in modes}
    if args.balanced:
        # Each mode occupies each position equally often over six rounds.
        orders = itertools.cycle(itertools.permutations(modes))
        schedule = ((mode, 1) for _ in range(args.samples) for mode in next(orders))
    else:
        schedule = ((mode, args.samples) for mode in modes)
    for mode, batch in schedule:
        if args.balanced:
            caught_up(primary, standby)
        durability(primary, mode)
        durations = samples[mode]
        for _ in range(batch):
            duration, _, _ = publish(len(saved), args.lines)
            durations.append(duration)
            if args.interval:
                time.sleep(args.interval)
            if len(durations) % 10 == 0:
                print(json.dumps(dict(mode=mode, sync=mode != "async", samples=len(durations),
                                      elapsed_ms=round(duration, 2),
                                      replay_ms=caught_up(primary, standby))), flush=True)
        if len(durations) == args.samples:
            print(json.dumps(dict(mode=mode, sync=mode != "async", samples=len(durations), lines=args.lines,
                                  median_ms=round(statistics.median(durations), 2),
                                  p95_ms=round(sorted(durations)[(95 * len(durations) - 1) // 100], 2),
                                  db_bytes=int(sql(primary, "SELECT pg_database_size('postgres')")))), flush=True)
    if args.balanced:
        durability(primary, "apply")
    # Keep synchronous replication active until the old writer is fenced.
    caught_up(primary, standby)
    fingerprint = """SELECT encode(sha256(convert_to(string_agg(
        id::text || ':' || version::text || ':' || encode(sha256(convert_to(body::text,'UTF8')),'hex'),
        ',' ORDER BY id), 'UTF8')), 'hex') FROM sessions"""
    original = sql(primary, fingerprint)
    before = time.monotonic()
    command("pg_ctl", "-D", primary / "data", "stop", "-m", "immediate" if args.crash else "fast")
    for host in hosts:
        assert probe(host + "/health") == 204
        assert probe(host + "/ready") == 503
    (root / "next").symlink_to(standby)
    (root / "next").replace(root / "rw")
    for host in hosts:
        assert probe(host + "/ready") == 503
    command("pg_ctl", "-D", standby / "data", "promote")
    wait(lambda: all(probe(host + "/ready") == 204 for host in hosts), "writer recovery")
    outage = round(1000 * (time.monotonic() - before))
    assert int(sql(standby, count)) == len(saved)
    assert sql(standby, fingerprint) == original
    for host in hosts:
        api(host, "/workspaces", phone["token"], status=401)
        assert api(host, saved[-1] + "?version_only=true", token) == {"version": 1}
    assert api(second, workspace + "/publish", token, request, "PUT") == receipt
    assert int(sql(standby, count)) == len(saved)
    publish(len(saved), 1)
    print(json.dumps(dict(acknowledged=len(saved) - 1, outage_ms=outage,
                          verified=True, crash=args.crash, revoked=True, idempotent=True, writable=True)), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lines", type=int, default=50)
    parser.add_argument("--samples", type=int, default=5)
    parser.add_argument("--interval", type=float, default=0)
    parser.add_argument("--balanced", action="store_true",
                        help="Interleave async, standby flush and replay in all six orders")
    parser.add_argument("--crash", action="store_true", help="Stop the disposable writer immediately")
    args = parser.parse_args()
    if args.balanced and args.samples % 6:
        parser.error("Use a multiple of six samples for a balanced run")
    if not __debug__:
        parser.error("Run this rehearsal with Python assertions enabled")
    if not (1 <= args.lines <= 10000 and 1 <= args.samples <= 500 and 0 <= args.interval <= 120):
        parser.error("Choose 1–10000 lines, 1–500 samples and 0–120 seconds between samples")
    with tempfile.TemporaryDirectory(dir="/tmp") as folder:
        root = Path(folder)
        primary, standby = root / "primary", root / "standby"
        (root / "rw").symlink_to(primary)
        password = secrets.token_hex(18)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PWQ_", "PG", "AWS_"))}
        env.update(PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={root}/rw",
                   PWQ_LISTEN="127.0.0.1:0", PWQ_MEDIA_DIR=str(root / "media"),
                   PWQ_ADMIN_PASSWORD=password)
        env.update(PWQ_DB_MAX_CONNECTIONS="8", PWQ_DRAIN_SECONDS="3")
        with cluster(primary, env), server(env) as first, server(env) as second, cluster(
                standby, env, source=primary):
            exercise(root, primary, standby, (first, second), password, args)


if __name__ == "__main__":
    main()
