"""Measure publication and catalogue reads on a private Unix-socket PostgreSQL instance."""
import argparse
from collections import defaultdict
from contextlib import ExitStack
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import random
import secrets
import statistics
import subprocess
import tempfile
import time
import uuid

from accounts import api
from failover import cluster
from media import server
from physical_failover import sql

# Optional experiments apply only to this script's fresh disposable cluster.
GIN_EXPERIMENTS = {
    1: "ALTER SYSTEM SET gin_pending_list_limit='1MB'",
    4: "ALTER SYSTEM SET gin_pending_list_limit='4MB'",
    16: "ALTER SYSTEM SET gin_pending_list_limit='16MB'",
}


def summary(samples):
    return {"p50_ms": round(statistics.median(samples), 2),
            "p95_ms": round(sorted(samples)[(len(samples)*95 - 1)//100], 2)}


def pending(node):
    return json.loads(sql(node, """
        SELECT jsonb_build_array(
            (SELECT pending_tuples FROM pgstatginindex('transcript_words')),
            (SELECT pending_tuples FROM pgstatginindex('transcript_evidence')))
    """))


def stats(node):
    # Keep request inputs, UUIDs and publication bodies out of diagnostics.
    return json.loads(sql(node, """
        SELECT COALESCE(jsonb_object_agg(kind, measurements), '{}') FROM (
            SELECT CASE
                WHEN query LIKE 'INSERT INTO sessions%' THEN 'session_insert'
                WHEN query LIKE 'INSERT INTO revisions%' THEN 'revision_insert'
                WHEN query LIKE 'SELECT version,deleted,CASE%' THEN 'conditional_prior_read'
                WHEN query LIKE 'SELECT version,deleted,%' THEN 'prior_read'
                WHEN query LIKE 'SELECT (CASE WHEN%' THEN 'catalogue'
            END AS kind, jsonb_build_object('calls',calls,'mean_ms',round(mean_exec_time::numeric,2),
                'wal_per_call',round(wal_bytes/calls),'read_blocks',shared_blks_read) AS measurements
            FROM pg_stat_statements WHERE calls>0
        ) q WHERE kind IS NOT NULL
    """))


def exercise(node, hosts, password, args):
    rng = random.Random(17)
    words = random.Random(31)
    vocabulary = ["".join(words.choices("abcdefghijklmnopqrstuvwxyz", k=6)) for _ in range(4096)]

    def phrase(n):
        if args.varied:
            return " ".join(words.choices(vocabulary, k=13))
        return f"The ferry left the harbour {n}."

    def uid():
        return str(uuid.UUID(int=rng.getrandbits(128), version=4))

    base = hosts[0]
    token = api(base, "/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + api(base, "/workspaces", token)[0]["id"]
    cid = uid()
    clients = [HTTPConnection(host.removeprefix("http://"), timeout=45) for host in hosts]
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}

    def order(index):
        # Alternating AB, BA keeps paired runs close even during host load spikes.
        return reversed(range(len(hosts))) if index % 2 else range(len(hosts))

    def measure(side, path, body=None, status=200):
        request = clients[side]
        data = json.dumps(body).encode() if body else None
        start = time.monotonic_ns()
        request.request("PUT" if data else "GET", "/api/v1" + workspace + path, data, headers)
        response = request.getresponse()
        raw = response.read()
        duration = (time.monotonic_ns() - start)/1_000_000
        assert response.status == status, response.status
        return duration, json.loads(raw)

    def publish(side, index):
        session = dict(campaign_id=cid, id=uid(), campaign="Harbour", name=f"Trial {index}", live=False,
                       revision="1", operation_id=uid(), base=0, references=[], lines=[
                           dict(id=uid(), speaker="Robin", text=phrase(n),
                                actor=None, tag="ic", time="12:01", notes=[]) for n in range(args.lines)])
        duration, actual = measure(side, "/publish", session)
        assert actual == {"version": 1}
        return duration, session

    try:
        count = 0
        for threshold in args.sessions:
            while count < threshold - args.samples * len(hosts):
                publish(count % len(hosts), count)
                count += 1
            samples = [defaultdict(list) for _ in hosts]
            posted = []
            if args.queries:
                previous = pending(node)
                gin = defaultdict(list)
                sql(node, "SELECT pg_stat_statements_reset()")
            start = sql(node, "SELECT pg_current_wal_insert_lsn()")
            for i in range(args.samples):
                for side in order(i):
                    elapsed, session = publish(side, count)
                    samples[side]["publish"].append(elapsed)
                    if args.queries:
                        # Both full-text indexes receive every synthetic line. Check outside
                        # timed requests whether one or both pending lists were reduced.
                        current = pending(node)
                        cleaned = sum(new < old + args.lines for old, new in zip(previous, current))
                        gin[cleaned].append(elapsed)
                        previous = current
                    posted.append((side, session))
                    count += 1
            wal = int(sql(node, f"SELECT pg_current_wal_insert_lsn() - '{start}'::pg_lsn"))
            metrics = dict(sessions=count, lines=args.lines, samples_per_server=args.samples,
                           wal_per_publish=wal//len(posted),
                           db_size=int(sql(node, "SELECT pg_database_size('postgres')")))
            for name, endpoint in (("view", "/catalog?view=true"), ("versions", "/catalog?revisions=" + cid)):
                for i in range(args.samples + 1):
                    for side in order(i):
                        elapsed, response = measure(side, endpoint)
                        assert len(response["sessions"]) == count
                        if i:
                            samples[side][name].append(elapsed)
            if args.queries:
                metrics["gin_pending_list_limit"] = sql(node, "SHOW gin_pending_list_limit")
                metrics["relation_bytes"] = json.loads(sql(node, """
                    SELECT jsonb_object_agg(name, pg_total_relation_size(name::regclass))
                    FROM unnest(ARRAY['sessions','revisions','transcript_search']) AS names(name)
                """))
                metrics["gin_lists_reduced"] = {n: dict(summary(values), count=len(values))
                                                for n, values in gin.items()}
                metrics["sql"] = stats(node)
                sql(node, "SELECT pg_stat_statements_reset()")
            for writer, original in posted:
                # The other binary must accept a duplicate created before/after the upgrade.
                side = (writer + 1) % len(hosts)
                elapsed, receipt = measure(side, "/publish", original)
                assert receipt == {"version": 1}
                samples[side]["retry"].append(elapsed)
                update = dict(original, operation_id=uid(), revision="2")
                elapsed, receipt = measure(side, "/publish", update, 409)
                assert receipt["version"] == 1
                samples[side]["stale"].append(elapsed)
                update["base"] = 1
                elapsed, receipt = measure(side, "/publish", update)
                assert receipt == {"version": 2}
                samples[side]["replace"].append(elapsed)
            if args.queries:
                metrics["update_sql"] = stats(node)
            for label, timings in zip(("primary", "comparison"), samples):
                metrics[label] = {op: summary(values) for op, values in timings.items()}
            print(json.dumps(metrics), flush=True)
    finally:
        for connection in clients:
            connection.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lines", type=int, default=7200)
    parser.add_argument("--sessions", nargs="+", type=int, default=[20, 60, 100])
    parser.add_argument("--samples", type=int, default=8)
    parser.add_argument("--varied", action="store_true", help="Use 13 synthetic words from 4096 tokens per line")
    parser.add_argument("--backup", action="store_true", help="Measure a final gzip base backup, excluding WAL")
    parser.add_argument("--queries", action="store_true", help="Require pg_stat_statements and pgstattuple")
    parser.add_argument("--compare-bin", type=Path, help="Directory containing another trusted quill_server")
    parser.add_argument("--gin-pending-mb", type=int, choices=GIN_EXPERIMENTS,
                        help="Experiment with a pending-list limit in the disposable database only")
    args = parser.parse_args()
    if args.gin_pending_mb and not args.queries:
        parser.error("--gin-pending-mb requires --queries to measure the effect")
    if args.compare_bin:
        binary = args.compare_bin / "quill_server"
        if not binary.is_file() or not os.access(binary, os.X_OK):
            parser.error("Comparison directory must contain an executable quill_server")
    servers = 2 if args.compare_bin else 1
    group = args.samples * servers
    if (not __debug__ or not 1 <= args.lines <= 10000 or not 1 <= args.samples <= 20
            or max(args.sessions) > 160 or args.sessions[0] < group + servers
            or any(b-a < group for a, b in zip(args.sessions, args.sessions[1:]))):
        parser.error("Enable assertions. Choose 1-10000 lines, 1-20 samples, increasing session counts "
                     "up to 160, at least one warm-up and enough sessions for each sample group.")
    with tempfile.TemporaryDirectory(dir="/tmp") as folder:
        root = Path(folder)
        node = root / "db"
        password = secrets.token_hex(18)
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PWQ_", "PG", "AWS_"))}
        env.update(PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={node}",
                   PWQ_LISTEN="127.0.0.1:0", PWQ_MEDIA_DIR=str(root / "media"),
                   PWQ_ADMIN_PASSWORD=password)
        with cluster(node, env) as control:
            if args.queries:
                sql(node, "ALTER SYSTEM SET shared_preload_libraries='pg_stat_statements'")
                if args.gin_pending_mb:
                    sql(node, GIN_EXPERIMENTS[args.gin_pending_mb])
                subprocess.run([*control, "-l", node/"log", "restart"], env=env, check=True,
                               timeout=45, stdout=subprocess.DEVNULL)
                sql(node, "CREATE EXTENSION pg_stat_statements")
                sql(node, "CREATE EXTENSION pgstattuple")
            with ExitStack() as stack:
                hosts = [stack.enter_context(server(env))]
                if args.compare_bin:
                    other = dict(env, PATH=str(args.compare_bin.resolve()) + os.pathsep + env["PATH"])
                    hosts.append(stack.enter_context(server(other)))
                exercise(node, hosts, password, args)
            if args.backup:
                # This forces a checkpoint. Keep it outside all timed requests.
                directory = root / "archive"
                subprocess.run(["pg_basebackup", "-h", node, "-U", "test", "-c", "fast", "-F", "tar",
                                "-z", "-X", "none", "-D", directory], env=env, check=True, timeout=240)
                database = int(sql(node, "SELECT pg_database_size('postgres')"))
                archive = (directory / "base.tar.gz").stat().st_size
                # The base tar is deliberately incomplete without the separate WAL archive.
                print(json.dumps(dict(varied=args.varied, sessions=args.sessions[-1], lines=args.lines,
                                      database_bytes=database, gzip_base_bytes=archive)), flush=True)


if __name__ == "__main__":
    main()
