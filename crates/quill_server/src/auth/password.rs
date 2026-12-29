//! Confirm the current password before rotation or revoking other sessions.
use super::*;
use std::io::{IsTerminal, Read};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    current: String,
    replacement: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    pub(super) current: String,
}

pub(super) async fn verify(state: &AppState, user: &User, current: String) -> ApiResult<String> {
    user.account()?;
    let name: String = sqlx::query_scalar("SELECT username FROM users WHERE id=$1")
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
    let (uid, previous) = verify_password(state, &name, current).await.map_err(|e| {
        if e.0 == StatusCode::UNAUTHORIZED {
            ApiError(StatusCode::FORBIDDEN, "Current password is incorrect")
        } else {
            e
        }
    })?;
    if uid != user.id {
        return Err(UNAUTH);
    }
    Ok(previous)
}

pub(super) async fn lock_account(pool: &PgPool, user: &User, previous: &str) -> ApiResult<Tx> {
    let mut tx = pool.begin().await?;
    // Serialize before locking any device. A stale verification cannot
    // authorise another change after a password rotation or revocation.
    sqlx::query("UPDATE users SET attempts=0 WHERE id=$1 AND password_hash=$2 RETURNING id")
        .bind(user.id)
        .bind(previous)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(UNAUTH)?;
    // Same order as individual revocation. Device issuance must either finish
    // before our final DELETE or recheck a still-authorised device afterward.
    sqlx::query("SELECT id FROM devices WHERE user_id=$1 ORDER BY id FOR UPDATE")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    user.lock_device(&mut tx).await?;
    Ok(tx)
}

pub(super) async fn change(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Change>,
) -> ApiResult<StatusCode> {
    user.account()?;
    if body.current == body.replacement {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Choose a different password",
        ));
    }
    let previous = verify(&state, &user, body.current).await?;
    let permit = Arc::clone(&state.login)
        .try_acquire_owned()
        .map_err(|_| BUSY)?;
    let encoded = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash(&body.replacement)
    })
    .await
    .map_err(|_| BUSY)??;
    let tx = lock_account(&state.pool, &user, &previous).await?;
    replace(tx, user.id, &encoded, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn logout_others(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Confirm>,
) -> ApiResult<StatusCode> {
    let previous = verify(&state, &user, body.current).await?;
    let mut tx = lock_account(&state.pool, &user, &previous).await?;
    revoke_sessions(&mut tx, user.id, Some(user.device)).await?;
    activity::record(&mut tx, user.id, "Signed out other devices").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn revoke_sessions(tx: &mut Tx, uid: Uuid, keep: Option<Uuid>) -> ApiResult<()> {
    sqlx::query("DELETE FROM oauth_grants WHERE user_id=$1")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    // Cascades include approved QR logins, link requests and playback cookies.
    sqlx::query("DELETE FROM devices WHERE user_id=$1 AND id IS DISTINCT FROM $2")
        .bind(uid)
        .bind(keep)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn replace(mut tx: Tx, uid: Uuid, encoded: &str, recovery: bool) -> ApiResult<()> {
    sqlx::query("UPDATE users SET password_hash=$2,attempts=0,login_start=now() WHERE id=$1")
        .bind(uid)
        .bind(encoded)
        .execute(&mut *tx)
        .await?;
    super::recovery::clear(&mut tx, uid).await?;
    sqlx::query(
        "DELETE FROM password_factors WHERE user_id=$1 AND ($2 OR pending_until IS NOT NULL)",
    )
    .bind(uid)
    .bind(recovery)
    .execute(&mut *tx)
    .await?;
    revoke_sessions(&mut tx, uid, None).await?;
    if recovery {
        sqlx::query("UPDATE users SET email_verified=false WHERE id=$1")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM oauth_identities WHERE user_id=$1")
            .bind(uid)
            .execute(&mut *tx)
            .await?;
    }
    activity::record(
        &mut tx,
        uid,
        if recovery {
            "Operator reset password"
        } else {
            "Changed password"
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn recover(pool: &PgPool, name: &str) -> Result<(), Box<dyn std::error::Error>> {
    let name = username(name).map_err(|e| e.1)?;
    let input = std::io::stdin();
    if input.is_terminal() {
        return Err("Redirect a private password file to standard input".into());
    }
    let mut value = String::new();
    input.take(515).read_to_string(&mut value)?;
    let value = value
        .strip_suffix("\r\n")
        .or_else(|| value.strip_suffix('\n'))
        .unwrap_or(&value);
    if value.contains(['\r', '\n']) {
        return Err("Expected a single password line".into());
    }
    let encoded = hash(value).map_err(|e| e.1)?;
    let mut tx = pool.begin().await?;
    let uid = sqlx::query_scalar("SELECT id FROM users WHERE username=$1 FOR NO KEY UPDATE")
        .bind(name)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or("Unknown account")?;
    replace(tx, uid, &encoded, true).await.map_err(|e| e.1)?;
    println!("Password reset. Devices revoked and sign-in providers unlinked.");
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    current: String,
    email: String,
}

pub(super) async fn contact(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Contact>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let email = body.email.trim();
    if !email.is_empty()
        && (email.len() > 254
            || email.chars().any(|c| c.is_control() || c.is_whitespace())
            || !email.split_once('@').is_some_and(|(local, host)| {
                !local.is_empty()
                    && !host.contains('@')
                    && host.contains('.')
                    && host.split('.').all(|label| !label.is_empty())
            }))
    {
        return Err(INVALID);
    }
    let previous = verify(&state, &user, body.current).await?;
    let mut tx = lock_account(&state.pool, &user, &previous).await?;
    super::recovery::clear(&mut tx, user.id).await?;
    sqlx::query("UPDATE users SET contact_email=nullif($1,''),email_verified=false WHERE id=$2")
        .bind(email)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
