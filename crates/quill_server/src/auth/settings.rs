//! Account defaults are independent of campaign membership and never grant access.
use super::*;
#[path = "../../../quill_design/src/preferences.rs"]
mod browser;

pub(super) async fn read(State(state): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    let mut tx = user.begin(&state.pool).await?;
    let mut row: Value = sqlx::query_scalar("SELECT jsonb_build_object('username',u.username,
        'display_name',coalesce(s.display_name,''),'default_visibility',coalesce(s.default_visibility,'private'),
        'preferences',coalesce(s.preferences,'{}'::jsonb),'version',coalesce(s.version,0)) FROM users u LEFT JOIN account_settings s ON s.user_id=u.id WHERE u.id=$1")
        .bind(user.id).fetch_one(&mut *tx).await?;
    // Release the authentication transaction before the registry borrows a connection.
    tx.commit().await?;
    if user.can_sync_metadata() {
        let pages = crate::plugins::pages(&state.pool, user.id).await?;
        if pages.as_array().is_some_and(|pages| !pages.is_empty()) {
            row["plugins"] = pages;
        }
    }
    // Native device tokens can discover the UI but cannot read account
    // allowances or purchase anything. The browser signs in separately.
    if crate::entitlements::billing() {
        row["managed_billing"] = json!(true);
    }
    Ok(Json(row))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    base: i64,
    display_name: String,
    default_visibility: String,
    preferences: Option<browser::Preferences>,
}

pub(super) async fn update(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Update>,
) -> ApiResult<Json<Value>> {
    let name = body.display_name.trim();
    if body.preferences.as_ref().is_some_and(|p| !p.valid())
        || name.len() > 120
        || name.chars().any(char::is_control)
        || !matches!(
            body.default_visibility.as_str(),
            "private" | "selected" | "campaign" | "gm"
        )
    {
        return Err(INVALID);
    }
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("INSERT INTO account_settings(user_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    let version: i64 = sqlx::query_scalar(
        "UPDATE account_settings SET display_name=$1,default_visibility=$2,preferences=coalesce($5,preferences),version=version+1
        WHERE user_id=$3 AND version=$4 RETURNING version",
    )
    .bind(name)
    .bind(body.default_visibility)
    .bind(user.id)
    .bind(body.base)
    .bind(body.preferences.map(sqlx::types::Json))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError(
        StatusCode::CONFLICT,
        "Reopen account settings to review the latest changes.",
    ))?;
    crate::changes::account(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}

pub(super) async fn email(State(state): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let (address, verified): (Option<String>, bool) =
        sqlx::query_as("SELECT contact_email,email_verified FROM users WHERE id=$1")
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?;
    Ok(Json(
        json!({"email":address,"verified":verified,"recovery":state.mail.is_some()}),
    ))
}
