//! Account-private activity. Only completed operations are recorded. Never
//! accept labels, IDs, addresses, external claims or device details as actions.
use super::*;

const MAX_EVENTS: i64 = 50;

/// Call after other writes, immediately before committing the enclosing
/// transaction. Serialize the trim across replicas without locking unrelated
/// users or relying on a cleanup job.
pub(super) async fn record(tx: &mut Tx, uid: Uuid, action: &'static str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,3))")
        .bind(uid.to_string())
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO account_activity(user_id,action) VALUES($1,$2)")
        .bind(uid)
        .bind(action)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM account_activity WHERE user_id=$1 AND seq IN (
            SELECT seq FROM account_activity WHERE user_id=$1 ORDER BY seq DESC OFFSET $2)",
    )
    .bind(uid)
    .bind(MAX_EVENTS)
    .execute(&mut **tx)
    .await?;
    crate::changes::account(tx, uid).await?;
    Ok(())
}

pub(super) async fn list(State(state): State<AppState>, user: User) -> ApiResult<Json<Vec<Value>>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    Ok(Json(
        sqlx::query_scalar(
            "SELECT jsonb_build_object('at',at,'action',action) FROM account_activity
         WHERE user_id=$1 ORDER BY seq DESC LIMIT $2",
        )
        .bind(user.id)
        .bind(MAX_EVENTS)
        .fetch_all(&mut *tx)
        .await?,
    ))
}
