//! Explicit, bounded removal of expired sign-in metadata. Never touch user
//! identities, memberships, activity history, worker queues or media.
use serde_json::json;
use sqlx::PgPool;

const BATCH: i64 = 1000;
const AGE_HOURS: i32 = 24;

// Never count on ON DELETE CASCADE. Visit parents first and defer them to a
// later batch if they have *any* dependants, irrespective of expiration time.
// This keeps preview and apply counts comparable and limits actual deletions.
const LEAF_DEVICE: &str = "
    AND NOT EXISTS (SELECT FROM devices WHERE approved_by=d.id)
    AND NOT EXISTS (SELECT FROM desktop_requests WHERE approver=d.id)
    AND NOT EXISTS (SELECT FROM oauth_requests WHERE linking=d.id)
    AND NOT EXISTS (SELECT FROM streams WHERE device=d.id)";

const TABLES: &[(&str, &str)] = &[
    ("devices", LEAF_DEVICE),
    ("streams", ""),
    ("invitations", ""),
    ("desktop_requests", ""),
    ("oauth_requests", ""),
    ("oauth_grants", ""),
    ("oidc_role_hints", ""),
];

pub(crate) async fn expired(
    pool: &PgPool,
    database: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    if let Some(name) = database {
        crate::schema::confirm(&mut tx, name).await?;
        // Serialize with other maintenance runs and startup migrations.
        sqlx::query("SELECT pg_advisory_xact_lock(80818283)")
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
    }
    crate::schema::current(&mut tx).await?;
    let mut counts = json!({});
    for &(table, condition) in TABLES {
        // Identifiers and conditions only come from the static allowlist.
        // Keep ctid inside one statement, even for composite primary keys.
        let candidates = format!(
            "SELECT d.ctid FROM {table} d
             WHERE d.expires < now() - make_interval(hours => $1) {condition}
             ORDER BY d.expires, d.ctid LIMIT $2"
        );
        let n: i64 = if database.is_some() {
            let delete = format!(
                "WITH batch AS ({candidates} FOR UPDATE),
                 removed AS (DELETE FROM {table} WHERE ctid IN (SELECT ctid FROM batch) RETURNING 1)
                 SELECT count(*) FROM removed"
            );
            sqlx::query_scalar(&delete)
                .bind(AGE_HOURS)
                .bind(BATCH)
                .fetch_one(&mut *tx)
                .await?
        } else {
            sqlx::query_scalar(&format!("SELECT count(*) FROM ({candidates}) batch"))
                .bind(AGE_HOURS)
                .bind(BATCH)
                .fetch_one(&mut *tx)
                .await?
        };
        counts[table] = json!(n);
    }
    tx.commit().await?;
    println!(
        "{}",
        json!({"version":1,"applied":database.is_some(),"minimum_age_hours":AGE_HOURS,
               "batch_per_kind":BATCH,"counts":counts})
    );
    Ok(())
}
