//! Media maintenance and approved campaign deletions. Never infer ownership merely from an object name.
use super::*;
use sqlx::PgPool;
use std::collections::HashSet;

pub(crate) async fn maintain(pool: &PgPool, clean: bool) -> ApiResult<()> {
    let store = STORAGE.get().ok_or_else(unavailable)?;
    audit(pool, store).await?;
    if clean {
        purge(pool, store).await?;
        prune(pool, store).await?;
        audit(pool, store).await?;
    }
    Ok(())
}

async fn audit(pool: &PgPool, store: &'static storage::Storage) -> ApiResult<()> {
    // A consistent audit needs a quiet server. Treat unknown files, including
    // legacy partial writes, as report-only even if they look like PWQ keys.
    let mut unknown: HashSet<_> = store.inventory().await?.into_iter().collect();
    let mut issues = 0;
    let mut verified = 0;
    let uploads: Vec<(Uuid, i64, i32)> =
        sqlx::query_as("SELECT id,received,parts FROM audio_uploads")
            .fetch_all(pool)
            .await?;
    for (id, received, parts) in uploads {
        let chunks:Vec<(i64,i64,String)>=sqlx::query_as(
            "SELECT start_byte,length,digest FROM audio_chunks WHERE upload_id=$1 ORDER BY start_byte")
            .bind(id).fetch_all(pool).await?;
        let mut offset = 0;
        let mut invalid = chunks.len() != parts as usize;
        for (start, len, digest) in chunks {
            unknown.remove(&key(id, start, &digest).to_string());
            if start != offset {
                invalid = true
            }
            offset = start.checked_add(len).ok_or_else(unavailable)?;
            if store.verified(id, start, len, &digest).await.is_err() {
                issues += 1;
                eprintln!("Missing or invalid audio chunk {id} at byte {start}");
            } else {
                verified += 1;
            }
        }
        if offset != received || invalid {
            eprintln!("Inconsistent chunk manifest for {id}");
            issues += 1;
        }
    }
    let pending: Vec<(Uuid, i64, String)> =
        sqlx::query_as("SELECT upload_id,start_byte,digest FROM audio_staging UNION ALL SELECT upload_id,start_byte,digest FROM deleted_chunks")
            .fetch_all(pool)
            .await?;
    for (id, start, digest) in &pending {
        let name = key(*id, *start, digest).to_string();
        unknown.remove(&name);
        unknown.remove(&format!("{name}.part"));
    }
    let unfinished: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audio_uploads WHERE received<size AND NOT retired",
    )
    .fetch_one(pool)
    .await?;
    let superseded:i64=sqlx::query_scalar("SELECT count(*) FROM audio_uploads u WHERE received=size AND NOT EXISTS(SELECT FROM audio_tracks a WHERE a.upload_id=u.id)").fetch_one(pool).await?;
    let stale:i64=sqlx::query_scalar("SELECT count(*) FROM audio_uploads u WHERE received<size AND updated_at<now()-interval '7 days'
        AND (NOT retired OR parts>0) AND NOT EXISTS(SELECT FROM audio_staging WHERE upload_id=u.id AND touched>=now()-interval '7 days')").fetch_one(pool).await?;
    println!(
        "Verified chunks: {verified}, invalid: {issues}, unfinished uploads: {unfinished}, stale uploads: {stale}, staged chunks: {}, untracked objects: {}, superseded recordings retained: {superseded}",
        pending.len(),
        unknown.len()
    );
    if issues == 0 {
        Ok(())
    } else {
        Err(unavailable())
    }
}

async fn prune(pool: &PgPool, store: &'static storage::Storage) -> ApiResult<()> {
    // Retire first, atomically moving the manifest to durable deletion intents.
    // A crash between deleting an object and clearing its intent is retryable.
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM audio_uploads WHERE received<size AND updated_at<now()-interval '7 days'
        AND (NOT retired OR parts>0)",
    )
    .fetch_all(pool)
    .await?;
    for id in ids {
        let mut tx = upload_lock(pool, id).await?;
        let changed=sqlx::query("UPDATE audio_uploads SET retired=true,received=0,parts=0 WHERE id=$1
            AND received<size AND updated_at<now()-interval '7 days'
            AND NOT EXISTS(SELECT FROM audio_tracks WHERE upload_id=$1)
            AND NOT EXISTS(SELECT FROM audio_staging WHERE upload_id=$1 AND touched>=now()-interval '7 days')")
            .bind(id).execute(&mut *tx).await?;
        if changed.rows_affected() == 1 {
            sqlx::query("WITH removed AS (DELETE FROM audio_chunks WHERE upload_id=$1 RETURNING upload_id,start_byte,digest)
                INSERT INTO audio_staging SELECT upload_id,start_byte,digest,'-infinity'::timestamptz FROM removed ON CONFLICT DO NOTHING")
                .bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    let stale:Vec<(Uuid,i64,String)>=sqlx::query_as("SELECT upload_id,start_byte,digest FROM audio_staging WHERE touched<now()-interval '7 days'")
        .fetch_all(pool).await?;
    for (id, start, digest) in stale {
        let mut tx = upload_lock(pool, id).await?;
        let claimed=sqlx::query("DELETE FROM audio_staging WHERE upload_id=$1 AND start_byte=$2 AND digest=$3
            AND touched<now()-interval '7 days'
            AND NOT EXISTS(SELECT FROM audio_chunks WHERE upload_id=$1 AND start_byte=$2 AND digest=$3)")
            .bind(id).bind(start).bind(&digest).execute(&mut *tx).await?;
        if claimed.rows_affected() == 1 {
            store.remove(id, start, &digest).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

// A single consumer per process. A restart also drains durable work left
// behind after an interruption. Multiple servers may safely share a queue.
static PURGE: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn request_purge() {
    PURGE.notify_one();
}

pub(crate) fn schedule_purge(pool: PgPool, metrics: std::sync::Arc<crate::operations::Metrics>) {
    tokio::spawn(async move {
        let Some(store) = STORAGE.get() else { return };
        loop {
            if purge(&pool, store).await.is_ok() {
                // Another replica can disappear between committing its
                // deletion intent and waking its local consumer.
                let _ = tokio::time::timeout(std::time::Duration::from_secs(60), PURGE.notified())
                    .await;
            } else {
                metrics.purge_failed();
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            }
        }
    });
}

async fn purge(pool: &PgPool, store: &'static storage::Storage) -> ApiResult<()> {
    loop {
        let pending: Vec<(Uuid,i64,String)> = sqlx::query_as(
            "SELECT upload_id,start_byte,digest FROM deleted_chunks ORDER BY upload_id,start_byte LIMIT 128")
            .fetch_all(pool).await?;
        if pending.is_empty() {
            return Ok(());
        }
        // A wrong bucket may report every delete as successful. Verify the
        // binding before consuming a batch of durable deletion intents.
        probe::check().await?;
        for (id, start, digest) in pending {
            let mut tx = upload_lock(pool, id).await?;
            let removed = sqlx::query(
                "DELETE FROM deleted_chunks WHERE upload_id=$1 AND start_byte=$2 AND digest=$3",
            )
            .bind(id)
            .bind(start)
            .bind(&digest)
            .execute(&mut *tx)
            .await?;
            if removed.rows_affected() == 1 {
                store.remove(id, start, &digest).await?;
            }
            tx.commit().await?;
        }
    }
}
