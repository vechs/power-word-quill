//! Operator-only invalidation on a fenced, restored database. Never run at
//! startup. No public route, implicit migrations, storage access or bootstrap.
use crate::schema;
use sqlx::{PgPool, Postgres, Transaction};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// The operator must block external connections for the maintenance window.
// Check again before commit even if a connection pooler was left active.
async fn offline(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    let other_clients: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE datname=current_database()
            AND pid <> pg_backend_pid() AND coalesce(backend_type,'client backend')='client backend')",
    )
    .fetch_one(&mut **tx)
    .await?;
    if other_clients {
        return Err("Stop all replicas and disconnect other database clients first.".into());
    }
    Ok(())
}

pub(super) async fn invalidate(pool: &PgPool, name: &str) -> Result<()> {
    let mut tx = pool.begin().await?;
    schema::confirm(&mut tx, name).await?;
    // Serialize with startup migrations. Lock contention fails closed.
    sqlx::query("SET LOCAL lock_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(80818283)")
        .execute(&mut *tx)
        .await?;
    offline(&mut tx).await?;
    schema::current(&mut tx).await?;
    // Device removal also invalidates playback streams. Revoking microphone
    // rooms retires interrupted takes, preserving already completed tracks.
    // A backup may resurrect a spent recovery code. Keep enrolled factors
    // required, but discard those codes and any unconfirmed setup secrets.
    sqlx::raw_sql(
        "DELETE FROM account_codes;
         DELETE FROM password_factors WHERE pending_until IS NOT NULL;
         UPDATE password_factors SET recovery='{}';
         DELETE FROM invitations;
         UPDATE extension_deliveries SET status='cancelled' WHERE status='queued';
         DELETE FROM public_handouts;
         DELETE FROM intelligence_runs WHERE status IN ('queued','running','failed');
         DELETE FROM desktop_requests;
         DELETE FROM oauth_requests;
         DELETE FROM oauth_grants;
         DELETE FROM oidc_role_hints;
         DELETE FROM devices;
         DELETE FROM microphone_rooms;
         UPDATE inference_workers SET token_hash=NULL WHERE token_hash IS NOT NULL;
         UPDATE inference_jobs SET status='cancelled',lease=NULL,expires=NULL,prompt=NULL,phase=NULL,finished_at=now()
            WHERE status IN ('queued','running');
         SELECT pg_stat_clear_snapshot();",
    ).execute(&mut *tx).await?;
    offline(&mut tx).await?;
    tx.commit().await?;
    println!(
        "Restored credentials invalidated. Review passwords, linked identities, memberships and access before allowing traffic."
    );
    Ok(())
}
