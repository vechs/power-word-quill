//! Durable, generation-fenced retirement and revision-fenced backup scheduling.
use super::*;

pub(super) async fn retire(tx: &mut Tx, payer: Uuid, key: Uuid) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO pwq_backups.backup_retirements AS r(id,payer) VALUES ($1,$2)
        ON CONFLICT(id) DO UPDATE SET generation=gen_random_uuid(),retry_at=clock_timestamp()
        WHERE r.payer=excluded.payer",
    )
    .bind(key)
    .bind(payer)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn purge(pool: &PgPool, p: &Plugin, payer: Uuid, key: Uuid) -> ApiResult<()> {
    let mut tx = begin(pool, p, None).await?;
    let generation: Option<Uuid> = sqlx::query_scalar(
        "UPDATE pwq_backups.backup_retirements SET generation=gen_random_uuid(),
           retry_at=clock_timestamp()+interval '5 minutes'
         WHERE id=$1 AND payer=$2 AND retry_at<=clock_timestamp()
         AND NOT EXISTS(SELECT FROM pwq_backups.objects WHERE id=$1
           AND (ready OR kind<>'backup' OR payer<>$2)) RETURNING generation",
    )
    .bind(key)
    .bind(payer)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    let Some(generation) = generation else {
        return Ok(());
    };
    objects::delete(p, payer, key).await?;
    let mut tx = begin(pool, p, None).await?;
    sqlx::query("SELECT id FROM pwq_backups.objects WHERE id=$1 FOR UPDATE")
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
    if sqlx::query(
        "DELETE FROM pwq_backups.backup_retirements WHERE id=$1 AND payer=$2
           AND generation=$3 AND retry_at>clock_timestamp()",
    )
    .bind(key)
    .bind(payer)
    .bind(generation)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1
    {
        sqlx::query("DELETE FROM pwq_backups.objects WHERE id=$1 AND payer=$2 AND kind='backup' AND NOT ready")
            .bind(key).bind(payer).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn sweep(pool: &PgPool, p: &Plugin, stop: &watch::Receiver<bool>) -> ApiResult<()> {
    let mut tx = begin(pool, p, None).await?;
    sqlx::query(
        "INSERT INTO pwq_backups.backup_retirements(id,payer)
        SELECT id,payer FROM pwq_backups.objects o
        WHERE o.kind='backup' AND NOT o.ready AND o.created<=now()-interval '1 hour'
         AND NOT EXISTS(SELECT FROM pwq_backups.backup_retirements r WHERE r.id=o.id)
        ORDER BY o.created,o.id LIMIT 100 FOR UPDATE OF o SKIP LOCKED ON CONFLICT DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    let due: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT payer,id FROM pwq_backups.backup_retirements
        WHERE retry_at<=statement_timestamp() ORDER BY retry_at,id LIMIT 100",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    for (payer, key) in due {
        if *stop.borrow() {
            break;
        }
        if purge(pool, p, payer, key).await.is_err() {
            eprintln!("Snapshot cleanup deferred");
        }
    }
    Ok(())
}

async fn scheduled(pool: &PgPool, p: &Plugin) -> ApiResult<bool> {
    let mut tx = begin(pool, p, None).await?;
    let job:Option<(Uuid,Uuid,Uuid,Uuid,Uuid)>=sqlx::query_as(
        "WITH candidate AS (SELECT author,workspace_id,campaign_id FROM pwq_backups.backup_work
           WHERE due<=now() AND (until_at IS NULL OR until_at<=now())
           ORDER BY due,author,workspace_id,campaign_id LIMIT 1 FOR UPDATE SKIP LOCKED)
        UPDATE pwq_backups.backup_work w SET lease=gen_random_uuid(),until_at=now()+interval '15 minutes'
          FROM candidate c WHERE (w.author,w.workspace_id,w.campaign_id)=(c.author,c.workspace_id,c.campaign_id)
          RETURNING w.author,w.workspace_id,w.campaign_id,w.lease,w.revision")
        .fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    let Some((payer, workspace, campaign, lease, revision)) = job else {
        return Ok(false);
    };
    let result = publish::snapshot(
        pool,
        p,
        None,
        Scope {
            payer,
            workspace,
            campaign,
        },
    )
    .await;
    // A departed author needs a new edit or an explicit manual snapshot
    // after rejoining. Do not endlessly rescan inaccessible campaigns.
    let done = matches!(
        result,
        Ok(_) | Err(ApiError(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND, _))
    );
    if done
        && sqlx::query(
            "DELETE FROM pwq_backups.backup_work
        WHERE author=$1 AND workspace_id=$2 AND campaign_id=$3 AND lease=$4 AND revision=$5",
        )
        .bind(payer)
        .bind(workspace)
        .bind(campaign)
        .bind(lease)
        .bind(revision)
        .execute(pool)
        .await?
        .rows_affected()
            == 1
    {
        return Ok(true);
    }
    sqlx::query(
        "UPDATE pwq_backups.backup_work SET lease=NULL,until_at=NULL,due=now()+interval '1 hour'
        WHERE author=$1 AND workspace_id=$2 AND campaign_id=$3 AND lease=$4",
    )
    .bind(payer)
    .bind(workspace)
    .bind(campaign)
    .bind(lease)
    .execute(pool)
    .await?;
    Ok(true)
}

pub(in crate::plugins) async fn run(
    p: &'static Plugin,
    pool: PgPool,
    mut stop: watch::Receiver<bool>,
) {
    let mut cleanup = tokio::time::interval(Duration::from_secs(60));
    let mut snapshots = tokio::time::interval(Duration::from_secs(300));
    cleanup.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    snapshots.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    while !*stop.borrow() {
        tokio::select! {
            _=stop.changed()=>break,
            _=cleanup.tick()=>{
                if sweep(&pool,p,&stop).await.is_err(){ eprintln!("Snapshot sweep deferred"); }
            }
            _=snapshots.tick()=>{
                for _ in 0..128 {
                    if *stop.borrow() || !matches!(scheduled(&pool,p).await,Ok(true)) { break }
                }
            }
        }
    }
}
