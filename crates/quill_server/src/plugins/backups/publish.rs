//! Manual and scheduled snapshots use the same redacted, verified upload path.
use super::*;
use futures_util::TryStreamExt;

async fn capture(tx: &mut Tx, scope: Scope) -> ApiResult<Snapshot> {
    let mut rows = sqlx::query_as::<_, (Uuid, String, i64, String, String)>(
        "SELECT id,kind,version,body->>'title',body->>'text' FROM materials
        WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3
        ORDER BY id",
    )
    .bind(scope.workspace)
    .bind(scope.campaign)
    .bind(scope.payer)
    .fetch(&mut **tx);
    let mut documents = Vec::new();
    let mut size = 0;
    while let Some((id, kind, version, title, text)) = rows.try_next().await? {
        size += title.len() + text.len() + kind.len() + std::mem::size_of::<Document>();
        if size > codec::MAX_PLAIN {
            return Err(codec::LARGE);
        }
        documents.push(Document {
            id,
            kind,
            version,
            body: Body { title, text },
        });
    }
    Ok(Snapshot {
        version: 1,
        workspace: scope.workspace,
        campaign: scope.campaign,
        documents,
    })
}

async fn current(tx: &mut Tx, scope: Scope, expected: &[(Uuid, i64)]) -> ApiResult<()> {
    let mut rows = sqlx::query_as::<_, (Uuid, i64)>(
        "SELECT id,version FROM materials WHERE workspace_id=$1 AND campaign_id=$2
         AND author=$3 ORDER BY id FOR SHARE",
    )
    .bind(scope.workspace)
    .bind(scope.campaign)
    .bind(scope.payer)
    .fetch(&mut **tx);
    for row in expected {
        if rows.try_next().await?.as_ref() != Some(row) {
            return Err(CONFLICT);
        }
    }
    if rows.try_next().await?.is_some() {
        return Err(CONFLICT);
    }
    Ok(())
}

pub(super) async fn create(
    State(state): State<AppState>,
    user: User,
    Path((workspace, campaign)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    let scope = Scope {
        payer: user.id,
        workspace,
        campaign,
    };
    let id = snapshot(&state.pool, provider()?, Some(&user), scope).await?;
    Ok(Json(json!({"id":id})))
}

pub(super) async fn snapshot(
    pool: &PgPool,
    p: &Plugin,
    user: Option<&User>,
    scope: Scope,
) -> ApiResult<Option<Uuid>> {
    let _slot = CAPACITY.try_acquire().map_err(|_| UNAVAILABLE)?;
    let mut tx = begin(pool, p, user).await?;
    scope.access(&mut tx, false).await?;
    let saved = capture(&mut tx, scope).await?;
    tx.commit().await?;
    if saved.documents.is_empty() {
        return Ok(None);
    }
    let revisions: Vec<_> = saved.documents.iter().map(|d| (d.id, d.version)).collect();
    let (data, digest) = tokio::task::spawn_blocking(move || codec::encode(&saved))
        .await
        .map_err(|_| UNAVAILABLE)??;
    let size = data.len();
    let mut tx = begin(pool, p, user).await?;
    scope.access(&mut tx, false).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,82))")
        .bind(scope.payer.to_string())
        .execute(&mut *tx)
        .await?;
    current(&mut tx, scope, &revisions).await?;
    let latest: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT id,digest,ready FROM pwq_backups.objects WHERE payer=$1 AND workspace=$2
          AND campaign=$3 AND kind='backup' ORDER BY created DESC LIMIT 1 FOR SHARE",
    )
    .bind(scope.payer)
    .bind(scope.workspace)
    .bind(scope.campaign)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((id, old, ready)) = latest
        && old == digest
    {
        if ready {
            tx.commit().await?;
            return Ok(Some(id));
        }
        return Err(CONFLICT);
    }
    let key = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO pwq_backups.objects(id,payer,workspace,campaign,kind,size,digest)
        VALUES($1,$2,$3,$4,'backup',$5,$6)",
    )
    .bind(key)
    .bind(scope.payer)
    .bind(scope.workspace)
    .bind(scope.campaign)
    .bind(size as i64)
    .bind(&digest)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    objects::put(p, scope.payer, key, data).await?;
    let bytes = objects::get(p, scope.payer, key, size).await?;
    tokio::task::spawn_blocking(move || {
        codec::decode(
            &Meta {
                scope,
                digest,
                size,
            },
            &bytes,
        )
        .map(drop)
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    // Read permission or source revisions may have changed during external I/O.
    // Leave the reservation hidden on cancellation. The sweep will reclaim it.
    let mut tx = begin(pool, p, user).await?;
    scope.access(&mut tx, false).await?;
    current(&mut tx, scope, &revisions).await?;
    let row = sqlx::query("SELECT id FROM pwq_backups.objects WHERE id=$1 AND payer=$2 FOR UPDATE")
        .bind(key)
        .bind(scope.payer)
        .fetch_optional(&mut *tx)
        .await?;
    if row.is_some()
        && sqlx::query(
            "UPDATE pwq_backups.objects SET ready=true
         WHERE id=$1 AND payer=$2 AND NOT ready AND created>clock_timestamp()-interval '1 hour'
         AND NOT EXISTS(SELECT FROM pwq_backups.backup_retirements WHERE id=$1)",
        )
        .bind(key)
        .bind(scope.payer)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1
    {
        tx.commit().await?;
        return Ok(Some(key));
    }
    jobs::retire(&mut tx, scope.payer, key).await?;
    tx.commit().await?;
    jobs::purge(pool, p, scope.payer, key).await?;
    Err(CONFLICT)
}
