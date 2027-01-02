//! Durable at-least-once delivery. An event UUID survives a dispatcher
//! crash. A stale completion can never acknowledge a later claim.
use super::*;

type Claim = (Uuid, String, Value, i64);

async fn deliver(p: &Plugin, pool: &PgPool) -> ApiResult<bool> {
    let Some(service) = &p.remote else {
        return Ok(false);
    };
    let claim: Option<Claim> = sqlx::query_as(
        "WITH candidate AS (SELECT d.plugin,d.event FROM pwq_plugins.delivery d
         JOIN pwq_plugins.installed i ON i.id=d.plugin WHERE d.plugin=$1 AND i.version=$2
           AND i.enabled AND NOT i.paused AND d.kind=ANY(i.subscriptions)
           AND d.kind=ANY($3) AND d.due<=now() AND d.attempts<10
         ORDER BY d.due LIMIT 1 FOR UPDATE OF d SKIP LOCKED)
         UPDATE pwq_plugins.delivery d SET due=now()+interval '30 seconds',generation=generation+1,
           attempts=attempts+1 FROM candidate c WHERE d.plugin=c.plugin AND d.event=c.event
         RETURNING d.event,d.kind,d.data,d.generation",
    )
    .bind(&p.id)
    .bind(&p.version)
    .bind(&p.subscriptions)
    .fetch_optional(pool)
    .await?;
    let Some((id, kind, data, generation)) = claim else {
        return Ok(false);
    };
    let body = json!({"id":id,"type":kind,"data":data});
    let received = service
        .request("events", Some(&body))
        .await
        .is_ok_and(|v| v.is_null());
    let sql = if received {
        "DELETE FROM pwq_plugins.delivery WHERE plugin=$1 AND event=$2 AND generation=$3"
    } else {
        "UPDATE pwq_plugins.delivery SET due=now()+interval '1 second'*(1<<attempts)
         WHERE plugin=$1 AND event=$2 AND generation=$3"
    };
    sqlx::query(sql)
        .bind(&p.id)
        .bind(id)
        .bind(generation)
        .execute(pool)
        .await?;
    if !received {
        return Err(UNAVAILABLE);
    }
    Ok(true)
}

async fn check(p: &Plugin, pool: &PgPool) -> ApiResult<()> {
    let ok = if p.active(pool).await.is_ok() {
        p.healthy().await
    } else {
        false
    };
    sqlx::query(
        "UPDATE pwq_plugins.installed SET healthy=$1,checked=now() WHERE id=$2 AND version=$3",
    )
    .bind(ok)
    .bind(&p.id)
    .bind(&p.version)
    .execute(pool)
    .await?;
    if !ok {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

async fn refresh_next(p: &Plugin, pool: &PgPool) -> ApiResult<bool> {
    let id: Option<Uuid> = sqlx::query_scalar(
        "WITH candidate AS (SELECT account FROM pwq_plugins.refresh WHERE due<=now()
          ORDER BY due LIMIT 1 FOR UPDATE SKIP LOCKED)
         UPDATE pwq_plugins.refresh q SET due=now()+interval '2 minutes'
          FROM candidate c WHERE q.account=c.account RETURNING q.account",
    )
    .fetch_optional(pool)
    .await?;
    if let Some(account) = id {
        apply(pool, p, account).await?;
        return Ok(true);
    }
    Ok(false)
}

pub(super) async fn run(p: &'static Plugin, pool: PgPool, mut stop: watch::Receiver<bool>) {
    let mut heartbeat = tokio::time::interval(Duration::from_secs(30));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut ready = true;
    let mut active = false;
    while !*stop.borrow() {
        let delay = if active {
            Duration::from_millis(5)
        } else {
            Duration::from_secs(2)
        };
        tokio::select! {
            _=stop.changed()=>break,
            _=heartbeat.tick()=>ready=check(p,&pool).await.is_ok(),
            _=tokio::time::sleep(delay)=>{
                active=false;
                if ready && !p.subscriptions.is_empty(){
                    match deliver(p,&pool).await{
                        Ok(more)=>active=more,
                        Err(_)=>ready=false,
                    }
                }
                if ready && p.policy{
                    match refresh_next(p,&pool).await{
                        Ok(more)=>active|=more,
                        Err(_)=>ready=false,
                    }
                }
                if !ready{
                    let _result=sqlx::query("UPDATE pwq_plugins.installed SET healthy=false WHERE id=$1 AND version=$2 AND healthy")
                       .bind(&p.id).bind(&p.version).execute(&pool).await;
                }
            }
        }
    }
}
