//! Opt-in S3 identity and reachability checks, independent of public probe rate.
use super::*;
use crate::operations::Metrics;
use sqlx::PgPool;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::time::{sleep, timeout};

static EXPECTED: OnceLock<Uuid> = OnceLock::new();
static HEALTHY: AtomicBool = AtomicBool::new(false);
static FAILURES: AtomicU64 = AtomicU64::new(0);

fn objects() -> ApiResult<&'static dyn ObjectStore> {
    match STORAGE.get() {
        Some(storage::Storage::Objects(client)) if env::var_os("PWQ_S3_BUCKET").is_some() => {
            Ok(client.as_ref())
        }
        _ => Err(unavailable()),
    }
}

fn path(marker: Uuid) -> Key {
    Key::from(format!("pwq/probe/{marker}"))
}

async fn verify(marker: Uuid) -> ApiResult<()> {
    timeout(std::time::Duration::from_secs(5), async {
        let response = objects()?
            .get(&path(marker))
            .await
            .map_err(|_| unavailable())?;
        if response.meta.size != 16
            || response.bytes().await.map_err(|_| unavailable())?.as_ref() != marker.as_bytes()
        {
            return Err(unavailable());
        }
        Ok(())
    })
    .await
    .map_err(|_| unavailable())?
}

async fn expected(pool: &PgPool) -> ApiResult<Option<Uuid>> {
    Ok(sqlx::query_scalar("SELECT marker FROM media_probe")
        .fetch_optional(pool)
        .await?)
}

// This is an offline operator action. Do not let a running replica silently
// enrol an empty or unrelated bucket, or recreate a missing marker.
pub(crate) async fn initialize(pool: &PgPool) -> ApiResult<()> {
    objects()?;
    if let Some(marker) = expected(pool).await? {
        return verify(marker).await;
    }
    // Validate existing recordings before binding a populated database.
    maintenance::maintain(pool, false).await?;
    let marker = Uuid::new_v4();
    timeout(
        CHUNK_TIMEOUT,
        objects()?.put(&path(marker), marker.as_bytes().to_vec().into()),
    )
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?;
    verify(marker).await?;
    // Concurrent enrolment can leave a harmless, unreferenced 16-byte
    // object. A retry must verify the winner, never replace its binding.
    sqlx::query("INSERT INTO media_probe(marker) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(marker)
        .execute(pool)
        .await?;
    verify(expected(pool).await?.ok_or_else(unavailable)?).await
}

pub(crate) fn ready() -> bool {
    EXPECTED.get().is_none() || HEALTHY.load(Ordering::Acquire)
}

pub(crate) fn enabled() -> bool {
    EXPECTED.get().is_some()
}

pub(crate) fn failures() -> u64 {
    FAILURES.load(Ordering::Relaxed)
}

pub(crate) async fn check() -> ApiResult<()> {
    if let Some(&marker) = EXPECTED.get() {
        let result = verify(marker).await;
        HEALTHY.store(result.is_ok(), Ordering::Release);
        if result.is_err() {
            Metrics::media_failure(&FAILURES, "probe");
        }
        return result;
    }
    Ok(())
}

pub(crate) async fn configure(pool: &PgPool, monitor: bool) -> ApiResult<()> {
    if let Some(marker) = expected(pool).await? {
        objects()?;
        EXPECTED.set(marker).map_err(|_| unavailable())?;
        if !monitor {
            return check().await;
        }
        tokio::spawn(async move {
            loop {
                let seconds = if check().await.is_ok() { 15 } else { 3 };
                sleep(std::time::Duration::from_secs(seconds)).await;
            }
        });
    }
    Ok(())
}
