//! A player belongs to one account. Assignments require a pre-existing campaign
//! grant and never grant any privileges of their own.
use super::*;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/account/players", get(list).post(create))
        .route("/account/players/{id}", delete(remove))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/players",
            get(roster).post(assign),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/players/{assignment}",
            delete(unassign).put(set_level),
        )
}

async fn list(State(state): State<AppState>, user: User) -> ApiResult<Json<Vec<Value>>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let rows = sqlx::query_scalar("SELECT jsonb_build_object('id',p.id,'name',p.name,
         'assigned',EXISTS(SELECT FROM campaign_players a WHERE a.user_id=p.user_id AND a.player_id=p.id))
         FROM players p WHERE p.user_id=$1 ORDER BY lower(p.name),p.id")
        .bind(user.id).fetch_all(&mut *tx).await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Player {
    name: String,
}

async fn create(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Player>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let name = body.name.trim();
    if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let mut tx = user.begin(&state.pool).await?;
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO players(user_id,name) VALUES($1,$2) RETURNING id")
            .bind(user.id)
            .bind(name)
            .fetch_one(&mut *tx)
            .await?;
    crate::changes::account(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}

async fn remove(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("SELECT FROM players WHERE user_id=$1 AND id=$2 FOR UPDATE")
        .bind(user.id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let assigned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM campaign_players WHERE user_id=$1 AND player_id=$2)",
    )
    .bind(user.id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if assigned {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Remove this character from campaigns first.",
        ));
    }
    sqlx::query("DELETE FROM players WHERE user_id=$1 AND id=$2")
        .bind(user.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    crate::changes::account(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// Signed-in native devices can adjust levels in the same campaign as the
// owner or GM. A delegated QR browser keeps its existing read-only roster.
// The caller holds the device and membership locks for the whole transaction.
async fn can_set_level(
    tx: &mut Tx,
    user: &User,
    membership: &Membership,
    cid: Uuid,
) -> ApiResult<bool> {
    if !matches!(membership.check(cid, false)?, "owner" | "gm") {
        return Ok(false);
    }
    Ok(user.login
        || sqlx::query_scalar::<_, bool>(
            "SELECT NOT browser_qr FROM devices WHERE id=$1 AND user_id=$2",
        )
        .bind(user.device)
        .bind(user.id)
        .fetch_one(&mut **tx)
        .await?)
}

async fn roster(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    let can_set_level = can_set_level(&mut tx, &user, &m, cid).await?;
    sqlx::query("SELECT FROM campaigns WHERE workspace_id=$1 AND id=$2")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',a.assignment,'name',p.name,
            'user_id',a.user_id,'username',u.username,'level',a.level,'can_set_level',$4::boolean,
            'mine', CASE WHEN a.user_id=$3 THEN a.player_id END)
         FROM campaign_players a JOIN players p ON (p.user_id,p.id)=(a.user_id,a.player_id)
         JOIN users u ON u.id=a.user_id
         WHERE a.workspace_id=$1 AND a.campaign_id=$2 ORDER BY lower(p.name),a.assignment",
    )
    .bind(wid)
    .bind(cid)
    .bind(user.id)
    .bind(can_set_level)
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    player_id: Uuid,
}

async fn assign(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Assignment>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    if m.check(cid, false)? == "viewer" {
        return Err(DENIED);
    }
    sqlx::query("SELECT FROM players WHERE user_id=$1 AND id=$2 FOR SHARE")
        .bind(user.id)
        .bind(body.player_id)
        .fetch_one(&mut *tx)
        .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO campaign_players(workspace_id,campaign_id,user_id,player_id)
        SELECT $1,$2,$3,$4 FROM campaigns WHERE workspace_id=$1 AND id=$2 RETURNING assignment",
    )
    .bind(wid)
    .bind(cid)
    .bind(user.id)
    .bind(body.player_id)
    .fetch_one(&mut *tx)
    .await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Assigned a player character",
        None,
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}

async fn unassign(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    m.check(cid, false)?;
    let owner: Uuid = sqlx::query_scalar(
        "DELETE FROM campaign_players WHERE workspace_id=$1 AND campaign_id=$2 AND assignment=$3
        AND (user_id=$4 OR $5) RETURNING user_id",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .bind(m.owns(cid))
    .fetch_one(&mut *tx)
    .await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Removed a player character",
        Some(owner),
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LevelChange {
    // Missing fields are not explicit requests to clear an assignment's level.
    #[serde(deserialize_with = "Option::deserialize")]
    expected: Option<i32>,
    #[serde(deserialize_with = "Option::deserialize")]
    level: Option<i32>,
}

async fn set_level(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Json(body): Json<LevelChange>,
) -> ApiResult<StatusCode> {
    let (mut tx, membership) = user.workspace(&state.pool, wid).await?;
    if !can_set_level(&mut tx, &user, &membership, cid).await? {
        return Err(DENIED);
    }
    if body.level.is_some_and(|level| !(1..=20).contains(&level)) {
        return Err(INVALID);
    }
    let updated = sqlx::query_scalar::<_, Uuid>(
        "UPDATE campaign_players SET level=$4
         WHERE workspace_id=$1 AND campaign_id=$2 AND assignment=$3
           AND level IS NOT DISTINCT FROM $5 RETURNING user_id",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(body.level)
    .bind(body.expected)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError(
        StatusCode::CONFLICT,
        "The campaign roster changed. Reopen Characters and try again.",
    ))?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Changed a character level",
        Some(updated),
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
