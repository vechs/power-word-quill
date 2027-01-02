"""Run the optional v1 policy ledger on a disposable PostgreSQL writer."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import subprocess

from media import database, uid


def verify(env):
    command = ["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"]]

    def sql(statement, failure=None):
        result = subprocess.run(command, input=statement, capture_output=True, text=True, timeout=20)
        if failure is not None:
            assert result.returncode != 0 and failure in result.stderr, result.stderr
        else:
            assert result.returncode == 0, result.stderr
        return result.stdout.strip()

    def summary(user):
        return json.loads(sql(f"SELECT pwq_policy_summary('{user}');"))

    def apply(user, revision, slots=2, storage=70, expected="t", **changes):
        policy = dict(version=1, revision=revision, valid_until="2099-08-01T00:00:00Z",
                      tier="Sample", region="test",
                      allowances={"campaigns.owned": slots, "storage.bytes": storage,
                                  "models.monthly_bytes": 1000, "models.monthly_usd_micros": 15,
                                  "wizard.actor_mib": 5, "api.calls_per_minute": 1},
                      capabilities={"managed.relay": True, "developer.api": False, "hosted.mcp": True},
                      rates=[dict(model="alpha", input=1000000, output=2000000)],
                      carry_over={"storage_bytes": 4, "period": period, "used_usd_micros": 3})
        policy.update(changes)
        assert sql(f"SET ROLE pwq_runtime; SELECT pwq_apply_policy('{user}','{json.dumps(policy)}');") == expected

    sql("BEGIN;\n" + "\n".join(path.read_text() for path in sorted(
        Path("crates/quill_server/migrations").glob("*.sql"))) + "\nCOMMIT;")
    owner, other, w, w2, c, sid = [uid() for _ in range(6)]
    period = sql("SELECT pwq_policy.month_start();")
    assert sql("SELECT pwq_policy_enabled();") == "f"
    sql(f"""
        CREATE ROLE pwq_runtime;
        CREATE ROLE untrusted;
        INSERT INTO users(id,username,password_hash) VALUES
            ('{owner}','synthetic1','x'),('{other}','synthetic2','x');
        INSERT INTO workspaces VALUES ('{w}','first'),('{w2}','second');
        INSERT INTO memberships(workspace_id,user_id,role) VALUES
            ('{w}','{owner}','owner'),('{w}','{other}','editor'),('{w2}','{other}','owner');
        INSERT INTO sessions(workspace_id,campaign_id,id,version,body) VALUES
            ('{w}','{c}','{sid}',1,'{{}}');
        CREATE SCHEMA cloud;
    """)
    sql("SELECT pwq_enable_policy();", "Existing managed provider")
    sql("DROP SCHEMA cloud; SELECT pwq_enable_policy(); SELECT pwq_enable_policy();")
    sql("SET ROLE untrusted; SELECT pwq_enable_policy();", "permission denied")
    sql("SET ROLE untrusted; SELECT pwq_apply_policy(NULL,'{}');", "permission denied")
    sql("SET ROLE pwq_runtime; DELETE FROM pwq_policy.accounts;", "permission denied")
    assert summary(owner)["storage"]["used_bytes"] == 2
    sql(f"INSERT INTO campaigns VALUES ('{w}','{uid()}','no policy');", "policy unavailable")
    apply(owner, 1)
    apply(owner, 1)  # exact replay
    apply(owner, 1, slots=None, expected="f")
    apply(owner, 2, expected="f", allowances={"storage.bytes": 20})
    apply(owner, 2, expected="f", valid_until="1990-01-01T00:00:00Z")
    apply(owner, 2, expected="f", rates=[{"model": "alpha", "input": -1, "output": 1}])
    apply(owner, 2)
    apply(owner, 1, expected="f")
    apply(other, 1, slots=0)
    assert summary(other)["campaigns"] == {"owned": 0, "limit": 0}
    assert sql(f"SELECT pwq_policy_upload('{owner}','monster');") == str(5 * 1048576)
    # Consecutive attempts include a possible UTC minute boundary. At
    # most two can be admitted even if this fixture straddles that tick.
    calls = sql(f"SELECT pwq_policy_mcp_call('{owner}') FROM generate_series(1,3);").splitlines()
    assert calls[0] == "t" and "f" in calls
    # Competing requests against the same remaining slot cannot both commit.
    def compete(_):
        return subprocess.run(command, input=f"""
            BEGIN; INSERT INTO campaigns VALUES ('{w}','{uid()}','test'); SELECT pg_sleep(0.15); COMMIT;
        """, text=True, capture_output=True, timeout=10)
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(compete, range(2)))
    assert sum(r.returncode == 0 for r in results) == 1
    assert any("Owned campaign allowance exhausted" in r.stderr for r in results)
    assert summary(owner)["campaigns"]["owned"] == 2

    upload = uid()
    insert = f"""INSERT INTO audio_uploads(id,workspace_id,campaign_id,session_id,track,uploader,content_type,size)
                     VALUES ('{upload}','{w}','{c}','{sid}','mic','{owner}','audio/wav',"""
    sql(insert + "65);", "Storage allowance exhausted")
    sql(insert + "64);")
    assert summary(owner)["storage"]["used_bytes"] == 70
    sql(f"UPDATE sessions SET body='{{\"more\":1}}' WHERE id='{sid}';", "Storage allowance exhausted")
    sql(f"DELETE FROM audio_uploads WHERE id='{upload}';")
    assert summary(owner)["storage"]["used_bytes"] == 6

    # In staging there is no workspace owner. A declined offer returns to
    # its original payer, and a failed acceptance leaves the offer intact.
    staging, offer = uid(), uid()
    def move(source, destination):
        return f"""
            BEGIN; SET CONSTRAINTS ALL DEFERRED;
            UPDATE campaigns SET workspace_id='{destination}' WHERE workspace_id='{source}' AND id='{c}';
            UPDATE replication_heads SET workspace_id='{destination}' WHERE workspace_id='{source}' AND campaign_id='{c}';
            UPDATE sessions SET workspace_id='{destination}' WHERE workspace_id='{source}' AND campaign_id='{c}';
            COMMIT;
        """
    sql(f"""
        INSERT INTO workspaces VALUES ('{staging}','staging');
        INSERT INTO campaign_transfers (id,workspace_id,campaign_id,sender,recipient,staging)
            VALUES ('{offer}','{w}','{c}','{owner}','{other}','{staging}');
    """)
    sql(move(w, staging))
    assert summary(owner)["storage"]["used_bytes"] == 6
    sql(move(staging, w2), "Owned campaign allowance exhausted")
    sql(move(staging, w))
    sql(f"DELETE FROM campaign_transfers WHERE id='{offer}';")
    assert summary(owner)["storage"]["used_bytes"] == 6

    # The entire workspace moves or stays put, including existing documents.
    transfer = f"""BEGIN;
        UPDATE memberships SET role='editor' WHERE workspace_id='{w}' AND user_id='{owner}';
        UPDATE memberships SET role='owner' WHERE workspace_id='{w}' AND user_id='{other}';
        COMMIT;"""
    sql(transfer, "Owned campaign allowance exhausted")
    assert summary(owner)["campaigns"]["owned"] == 2
    apply(other, 2, slots=None, storage=4)
    sql(transfer, "Storage allowance exhausted")
    apply(other, 3, slots=None)
    sql(transfer)
    assert summary(other)["campaigns"] == {"owned": 2, "limit": None}
    assert summary(owner)["campaigns"]["owned"] == 0

    # A worker reserves the worst case. Completed charges retain the original
    # rate across policy refreshes. No duplicate settlement or released retry.
    job, lease = uid(), uid()
    sql(f"""
        INSERT INTO intelligence_runs(id,workspace_id,campaign_id,session_id,requester,version,operation_id,
             fingerprint,location,region,question,tags,anchors,batches,total,status,lease,bytes)
        VALUES ('{job}','{w}','{c}','{sid}','{other}',1,'{uid()}','abc','managed','test','q',
             '{{}}','{{}}','[]',1,'running','{lease}',1);
        INSERT INTO intelligence_usage(run,account,bytes) VALUES ('{job}','{other}',1);
    """)
    assert sql(f"SELECT pwq_policy_reserve('{job}','{lease}','alpha',11,2);") == "f"
    assert sql(f"SELECT pwq_policy_reserve('{job}','{lease}','alpha',10,2);") == "t"
    assert summary(other)["intelligence"]["used_usd_micros"] == 15
    apply(other, 4, rates=[{"model": "alpha", "input": 2000000, "output": 3000000}])
    settle = f"SELECT pwq_policy_settle('{job}','{lease}','alpha',4,1);"
    assert sql(settle) == "t" and sql(settle) == "f"
    assert summary(other)["intelligence"]["used_usd_micros"] == 9
    sql(f"UPDATE pwq_policy.accounts SET expires=now() WHERE id='{other}';")
    assert not summary(other)["capabilities"]["hosted_mcp"]
    sql(f"INSERT INTO campaigns VALUES ('{w}','{uid()}','expired');", "policy unavailable")
    sql(f"DELETE FROM sessions WHERE id='{sid}';")
    assert summary(other)["storage"]["used_bytes"] == 4


if __name__ == "__main__":
    with database() as temporary:
        verify(temporary)
