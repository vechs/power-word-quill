"""Exercise the populated migration and tenant boundaries on a disposable cluster."""
from pathlib import Path
import subprocess

from media import database, uid
from operations import sql


def exercise_integrity(env):
    migrations = Path("crates/quill_server/migrations")
    migration = (migrations / "0060_integrity.sql").read_text()
    before = [p.read_text() for p in sorted(migrations.glob("*.sql")) if int(p.name[:4]) < 60]
    sql(env, "\n".join(before))

    def reject(statement, reason):
        result = subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"]],
                                input=statement, text=True, capture_output=True, timeout=20)
        assert result.returncode and reason in result.stderr, result.stderr

    w, other, c, author, session, upload, material = (uid() for _ in range(7))
    nil = "00000000-0000-0000-0000-000000000000"
    sql(env, f"""
        INSERT INTO workspaces VALUES ('{w}','First'),('{other}','Second');
        INSERT INTO users(id,username,password_hash) VALUES ('{author}','synthetic','disabled');
        INSERT INTO memberships VALUES ('{w}','{author}','owner',NULL),('{other}','{author}','viewer','{nil}');
        INSERT INTO invitations(digest,workspace_id,role,campaign_id) VALUES
            ('workspace','{w}','viewer',NULL),('limited','{w}','viewer','{nil}');
        INSERT INTO sessions(workspace_id,campaign_id,id,version,body)
            VALUES ('{w}','{c}','{session}',1,'{{"lines":[]}}');
        INSERT INTO audio_uploads(id,workspace_id,campaign_id,session_id,track,uploader,content_type,size)
            VALUES ('{upload}','{w}','{c}','{session}','wav','{author}','audio/wav',32);
        INSERT INTO audio_tracks VALUES ('{w}','{c}','{session}','wrong','{upload}');
        INSERT INTO document_defaults VALUES ('{author}',NULL,NULL,false,false);
        INSERT INTO review_budgets VALUES ('{w}',NULL,'{author}','{author}',30);
        INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version)
            VALUES ('{w}','{c}','{material}','{author}','note','campaign','{{}}','{{"title":"Message","text":"Hello"}}',1);
        INSERT INTO material_reactions VALUES ('{w}','{c}','{material}','{author}','a',NULL);
    """)
    preflight = Path("scripts/check-campaign-integrity.sql").read_text()
    assert sql(env, preflight) == "audio_tracks|1"
    sql(env, "CREATE INDEX devices_by_user ON devices(id)")
    reject("BEGIN;\n" + migration + "\nCOMMIT;", "Check the definition and validity of index devices_by_user")
    sql(env, "DROP INDEX devices_by_user")
    sql(env, "CREATE INDEX CONCURRENTLY memberships_by_user ON memberships(user_id,workspace_id)")
    key = "SELECT 'memberships_by_user'::regclass::oid"
    original = sql(env, key)
    # Simulate the same all-or-nothing transaction as the startup migrator.
    reject("BEGIN;\n" + migration + "\nCOMMIT;", "audio_tracks_upload_scope_fk")
    assert sql(env, "SELECT to_regclass('devices_by_user') IS NULL") == "t"
    sql(env, "UPDATE audio_tracks SET track='wav'")
    sql(env, migration)
    assert not sql(env, preflight)
    assert sql(env, key) == original
    assert sql(env, "SELECT count(*) FROM memberships WHERE campaign_ref IS NULL") == "2"
    assert sql(env, "SELECT count(*) FROM invitations WHERE campaign_ref IS NULL") == "2"

    # Backfilled keys preserve nullable defaults and per-target reaction uniqueness.
    for table in ("document_defaults", "review_budgets", "material_reactions"):
        assert sql(env, f"SELECT count(row_key) FROM {table}") == "1"
        reject(f"INSERT INTO {table} SELECT (jsonb_populate_record(NULL::{table},"
               f"to_jsonb(t)||jsonb_build_object('row_key',gen_random_uuid()))).* FROM {table} t;",
               "duplicate key value violates unique constraint")
    reject(f"UPDATE audio_tracks SET session_id='{uid()}';", "audio_tracks_upload_scope_fk")
    reject(f"""INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version)
               SELECT '{other}',campaign_id,id,author,kind,visibility,recipients,body,version FROM materials;""",
           "materials_campaign_fk")
    reject(f"UPDATE memberships SET campaign_id='{c}' WHERE workspace_id='{other}';", "memberships_campaign_fk")
    reject(f"INSERT INTO campaign_owners VALUES ('{other}','{c}','{author}');", "campaign_owners_campaign_fk")
    reject(f"INSERT INTO invitations(digest,workspace_id,campaign_id,role) VALUES"
           f"('bad','{other}','{c}','viewer');", "invitations_campaign_fk")
    # An old writer can still publish a session first. Normal parent cleanup
    # and cascading track removal leave the independent tombstone intact.
    sql(env, f"""
        INSERT INTO sessions(workspace_id,campaign_id,id,version,body)
            VALUES ('{other}','{c}',gen_random_uuid(),1,'{{"lines":[]}}');
        INSERT INTO deleted_campaigns VALUES ('{w}','{c}');
        DELETE FROM materials WHERE workspace_id='{w}';
        DELETE FROM sessions WHERE workspace_id='{w}';
        DELETE FROM campaigns WHERE workspace_id='{w}';
    """)
    assert sql(env, "SELECT count(*) FROM audio_tracks") == "0"
    assert sql(env, "SELECT count(*) FROM deleted_campaigns") == "1"
    assert sql(env, "SELECT count(*) FROM campaigns") == "1"
    print("Populated upgrade, concurrent index reuse and scoped integrity passed")


if __name__ == "__main__":
    with database() as instance:
        exercise_integrity(instance)
