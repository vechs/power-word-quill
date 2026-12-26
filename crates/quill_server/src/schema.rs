//! Schema tools share the startup migration list and PostgreSQL lock.
//! Neither standalone operation boots the web service or initial account.
use crate::MIGRATIONS;
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) async fn confirm(tx: &mut Transaction<'_, Postgres>, expected: &str) -> Result<()> {
    let matches: bool = sqlx::query_scalar("SELECT current_database()::text = $1")
        .bind(expected)
        .fetch_one(&mut **tx)
        .await?;
    if !matches || expected.trim().is_empty() {
        return Err("Database name does not match. Verify the target before continuing.".into());
    }
    Ok(())
}

/// A missing table is normal before first launch. Missing markers in the
/// middle of the sequence or markers from a newer binary are not.
async fn installed(tx: &mut Transaction<'_, Postgres>) -> Result<Vec<i32>> {
    let initialized: bool = sqlx::query_scalar("SELECT to_regclass('schema_versions') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await?;
    if !initialized {
        return Ok(Vec::new());
    }
    let versions: Vec<i32> =
        sqlx::query_scalar("SELECT version FROM schema_versions ORDER BY version")
            .fetch_all(&mut **tx)
            .await?;
    if !versions
        .iter()
        .copied()
        .eq(MIGRATIONS.iter().take(versions.len()).map(|&(v, _)| v))
    {
        return Err(
            "Use a matching server release. Unknown or incomplete migration history.".into(),
        );
    }
    Ok(versions)
}

pub(super) async fn current(tx: &mut Transaction<'_, Postgres>) -> Result<()> {
    if installed(tx).await?.len() != MIGRATIONS.len() {
        return Err(
            "Pending migrations. Check the schema with the matching server release.".into(),
        );
    }
    Ok(())
}

pub(super) async fn check(pool: &PgPool) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    let versions = installed(&mut tx).await?;
    let pending: Vec<i32> = MIGRATIONS[versions.len()..]
        .iter()
        .map(|&(v, _)| v)
        .collect();
    tx.commit().await?;
    println!(
        "{}",
        json!({"installed": versions.last(), "target": MIGRATIONS.last().map(|m| m.0),
        "current":pending.is_empty(),"pending":pending})
    );
    Ok(())
}

pub(super) async fn migrate(pool: &PgPool, expected: Option<&str>) -> Result<()> {
    let mut tx = pool.begin().await?;
    if let Some(name) = expected {
        confirm(&mut tx, name).await?;
    }
    sqlx::query("SELECT pg_advisory_xact_lock(80818283)")
        .execute(&mut *tx)
        .await?;
    let completed = installed(&mut tx).await?.len();
    if completed == 0 {
        sqlx::query("CREATE TABLE IF NOT EXISTS schema_versions (version int PRIMARY KEY)")
            .execute(&mut *tx)
            .await?;
    }
    for &(version, sql) in &MIGRATIONS[completed..] {
        sqlx::query("INSERT INTO schema_versions VALUES ($1)")
            .bind(version)
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(sql).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}
