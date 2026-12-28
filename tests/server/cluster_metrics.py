"""Aggregate samples from synthetic workspaces over a private metrics port."""
from argparse import ArgumentParser
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import secrets
import subprocess
import time
import urllib.request

from media import database, uid
from operations import confirm, provision, run, sql
from replicas import probe


@contextmanager
def monitor(env, seconds):
    options = dict(env, PWQ_METRICS_LISTEN="127.0.0.1:0", PWQ_CLUSTER_METRICS_SECONDS=seconds)
    with subprocess.Popen(["quill_server"], env=options, stdout=subprocess.PIPE, text=True) as server:
        try:
            host = server.stdout.readline().split()[-1]
            address = server.stdout.readline().split()[-1]
            assert host.startswith("127.0.0.1:") and address.startswith("127.0.0.1:")
            def scrape():
                with urllib.request.urlopen("http://" + address + "/metrics", timeout=2) as response:
                    return response.read().decode()
            yield "http://" + host, scrape
        finally:
            server.terminate()
            server.wait(timeout=8)


def wait_for(scrape, up, timeout=24):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        body = scrape()
        if f"pwq_cluster_sample_up {up}" in body.splitlines():
            return body
        time.sleep(0.25)
    raise AssertionError("Missing cluster sample state")


def check(env, lint):
    def verify(body):
        if lint:
            subprocess.run(["promtool", "check", "metrics"], input=body, text=True, check=True)

    run(env, "--migrate-only", *confirm)
    workspace = uid()
    operator = dict(workspace_id=workspace, name="Synthetic coast", owner="captain",
                    password=secrets.token_hex(20), recording_limit=100)
    run(env, *provision, body=operator)
    sql(env, """
        INSERT INTO workspaces VALUES(gen_random_uuid(),'Normal'),(gen_random_uuid(),'Full'),
            (gen_random_uuid(),'Uncapped');
        INSERT INTO recording_limits(workspace_id,owner_limit)
            SELECT id,CASE name WHEN 'Full' THEN 0 WHEN 'Normal' THEN 200 END
            FROM workspaces WHERE name <> 'Synthetic coast';
        INSERT INTO sessions(workspace_id,campaign_id,id,version,body)
            SELECT id,gen_random_uuid(),gen_random_uuid(),1,'{}' FROM workspaces WHERE name='Synthetic coast';
        INSERT INTO audio_uploads(id,workspace_id,campaign_id,session_id,track,uploader,content_type,size,received)
            SELECT gen_random_uuid(),workspace_id,campaign_id,s.id,'private-track',u.id,'audio/wav',80,25
            FROM sessions s CROSS JOIN users u;
        UPDATE audio_uploads SET updated_at=now()-interval '9 days';
        INSERT INTO audio_staging(upload_id,start_byte,digest,touched)
            SELECT id,25,'private-digest',now()-interval '8 days' FROM audio_uploads;
        INSERT INTO inference_workers(id,workspace_id,name,capabilities,token_hash,last_seen)
            SELECT gen_random_uuid(),workspace_id,'private-worker','{llm}',n::text::bytea,
                CASE WHEN n=1 THEN now() END FROM sessions CROSS JOIN generate_series(1,2) n;
        INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version,status,
            created_at,not_before,expires,prompt)
            SELECT gen_random_uuid(),s.workspace_id,s.campaign_id,s.id,u.id,'llm',1,
                CASE WHEN n<=2 THEN 'queued' ELSE 'running' END,
                now()-interval '1 hour',
                CASE WHEN n=2 THEN now()+interval '1 hour' END,
                CASE WHEN n=3 THEN now()+interval '1 hour' WHEN n=4 THEN now()-interval '1 hour' END,
                'private-prompt'
            FROM sessions s CROSS JOIN users u CROSS JOIN generate_series(1,4) n;
        -- Synthetic workspace and managed leases use distinct pools. The
        -- second workspace worker is active even though its poll is old.
        INSERT INTO intelligence_runs(id, workspace_id, campaign_id, session_id, requester, version,
                operation_id, fingerprint, location, region, question, tags, anchors, batches, total,
                bytes, status, lease, worker_hash, expires, created, updated, deadline, model)
            SELECT gen_random_uuid(), s.workspace_id, s.campaign_id, s.id, u.id, 1,
                gen_random_uuid(), 'private-fingerprint', CASE n WHEN 2 THEN 'sponsored' WHEN 3 THEN 'managed' ELSE 'workspace' END,
                'private-region', 'private-question', '{}', '{}', '["private-batch"]', 3, 17,
                CASE WHEN n=1 THEN 'queued' WHEN n=7 THEN 'completed' WHEN n=8 THEN 'failed'
                     WHEN n=9 THEN 'cancelled' WHEN n=10 THEN 'stale' ELSE 'running' END,
                CASE WHEN n BETWEEN 2 AND 6 THEN gen_random_uuid() END,
                CASE WHEN n=4 THEN '2'::bytea ELSE 'private-hash'::bytea END,
                CASE WHEN n=5 THEN now()-interval '1 minute' ELSE now()+interval '1 minute' END,
                now()-interval '4 hours', now()-interval '2 minutes',
                CASE WHEN n=6 THEN now()-interval '1 minute' ELSE now()+interval '1 hour' END,
                'private-model'
            FROM sessions s CROSS JOIN users u CROSS JOIN generate_series(1,10) n;
    """)
    with monitor(env, "0") as (host, scrape):
        verify(scrape())
        assert "pwq_cluster_" not in scrape() and probe(host + "/metrics") == 404
    with monitor(env, "15") as (host, scrape):
        body = wait_for(scrape, 1, 5)
        verify(body)
        assert probe(host + "/metrics") == 404
        for name, values in [("workspaces", ("pressure", "unlimited", "normal", "high", "full")),
                             ("jobs", ("state", "queued", "scheduled", "running", "expired"))]:
            for value in values[1:]:
                assert f'pwq_cluster_{name}{{{values[0]}="{value}"}} 1' in body.splitlines()
        for name, expected in dict(reserved_bytes=80, received_bytes=25, pending_uploads=1,
                                   stale_uploads=1, stale_staged_chunks=1, pending_deletions=0,
                                   workers_registered=2, workers_recent=2).items():
            assert f"pwq_cluster_{name} {expected}" in body.splitlines()
        age, = (int(row.split()[-1]) for row in body.splitlines() if row.startswith("pwq_cluster_oldest_queue_seconds "))
        assert 3600 <= age < 3650
        for group, label, counts in [
            ("runs", "state", dict(queued=1, running=3, expired=1, overdue=1)),
            ("leases", "pool", dict(workspace=1, managed=2)),
        ]:
            for value, count in counts.items():
                assert f'pwq_cluster_intelligence_{group}{{{label}="{value}"}} {count}' in body.splitlines()
        wait, = (int(row.split()[-1]) for row in body.splitlines()
                 if row.startswith("pwq_cluster_intelligence_oldest_queue_seconds "))
        assert 120 <= wait < 170
        for private in [workspace, operator["name"], operator["owner"], operator["password"],
                        "private-track", "private-digest", "private-worker", "private-prompt",
                        "private-fingerprint", "private-region", "private-question", "private-batch",
                        "private-hash", "private-model"]:
            assert private not in body

        # Lock a sampled resource. Scrapes must remain independent of SQL,
        # stale readings must disappear, and normal readiness must stay live.
        command = ["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"]]
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as holder:
            try:
                holder.stdin.write("BEGIN; LOCK TABLE recording_limits IN ACCESS EXCLUSIVE MODE; SELECT 1;\n")
                holder.stdin.flush()
                assert holder.stdout.readline().strip() == "1"
                with ThreadPoolExecutor(4) as readers:
                    assert all("pwq_cluster_reserved_bytes 80" in t for t in readers.map(lambda _: scrape(), range(8)))
                failed = wait_for(scrape, 0)
                verify(failed)
                assert "pwq_cluster_reserved_bytes" not in failed
                assert "pwq_cluster_intelligence_" not in failed
                assert probe(host + "/ready") == 204
                # A recent staged write protects its upload from idle cleanup,
                # even if the last acknowledged bytes arrived nine days ago.
                sql(env, "UPDATE audio_staging SET touched=now(); DELETE FROM intelligence_runs")
            finally:
                holder.stdin.close()
                holder.wait(timeout=5)
        recovered = wait_for(scrape, 1)
        assert "pwq_cluster_reserved_bytes 80" in recovered
        assert "pwq_cluster_stale_uploads 0" in recovered
        assert "pwq_cluster_stale_staged_chunks 0" in recovered
        assert "pwq_cluster_workers_recent 1" in recovered
        samples = [line for line in recovered.splitlines() if line.startswith("pwq_cluster_intelligence_")]
        assert len(samples) == 7 and all(line.endswith(" 0") for line in samples)
    print("Private aggregate cluster gauges, nonblocking scrapes, timeout and recovery passed")


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--lint", action="store_true", help="Check representative scrapes with promtool")
    args = parser.parse_args()
    with database() as env:
        check(env, args.lint)
