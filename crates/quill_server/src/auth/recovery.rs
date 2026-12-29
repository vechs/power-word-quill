//! User-bound, single-use email challenges. Codes travel only in email and POST bodies.
use super::*;

const EXPIRED: ApiError = ApiError(
    StatusCode::BAD_REQUEST,
    "Request a fresh code or check your entry.",
);

pub(super) async fn clear(tx: &mut Tx, uid: Uuid) -> ApiResult<()> {
    sqlx::query("DELETE FROM account_codes WHERE user_id=$1")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    username: String,
}

pub(super) async fn request(
    State(state): State<AppState>,
    Json(body): Json<Request>,
) -> StatusCode {
    // Keep the public response independent of account existence and SMTP time.
    static SLOTS: Semaphore = Semaphore::const_new(8);
    if let Ok(permit) = SLOTS.try_acquire()
        && let Ok(name) = username(&body.username)
        && state.mail.is_some()
    {
        tokio::spawn(async move {
            let _permit = permit;
            let _ = send_code(&state, None, &name).await;
        });
    }
    StatusCode::NO_CONTENT
}

pub(super) async fn request_verification(
    State(state): State<AppState>,
    user: User,
) -> ApiResult<StatusCode> {
    user.account()?;
    send_code(&state, Some(&user), "").await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn send_code(state: &AppState, user: Option<&User>, name: &str) -> ApiResult<()> {
    let mail = state.mail.as_ref().ok_or(INVALID)?;
    let mut tx = state.pool.begin().await?;
    let reset = user.is_none();
    let (uid, email): (Uuid, String) = sqlx::query_as(
        "SELECT id,contact_email FROM users WHERE contact_email IS NOT NULL
        AND (id=$1 OR ($1 IS NULL AND username=$2 AND email_verified)) FOR NO KEY UPDATE",
    )
    .bind(user.map(|u| u.id))
    .bind(name)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(INVALID)?;
    if let Some(user) = user {
        user.lock_device(&mut tx).await?;
    }
    let recipient = mail::address(&email)?;
    let purpose = if reset { "reset" } else { "verify" };
    reserve_mail(&mut tx, uid, purpose).await?;
    let code = secret();
    sqlx::query(
        "INSERT INTO account_codes(user_id,purpose,digest) VALUES($1,$2,$3)
         ON CONFLICT(user_id,purpose) DO UPDATE SET digest=excluded.digest, expires=excluded.expires",
    )
    .bind(uid)
    .bind(purpose)
    .bind(digest(&code))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if !mail.account(recipient, &code, reset).await {
        return Err(ApiError(
            StatusCode::SERVICE_UNAVAILABLE,
            "Unable to deliver mail. Try again later.",
        ));
    }
    Ok(())
}

// Bound account email on open-registration installations too. This lock
// covers only a rolling window of at most 120 rows, never SMTP itself.
async fn reserve_mail(tx: &mut Tx, uid: Uuid, purpose: &str) -> ApiResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(80818285)")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM account_deliveries WHERE sent_at < clock_timestamp()-interval '1 hour'",
    )
    .execute(&mut **tx)
    .await?;
    let result = sqlx::query(
        "INSERT INTO account_deliveries(user_id,purpose)
         SELECT $1::uuid,$2::text FROM account_deliveries
         HAVING count(*) < 120 AND count(*) FILTER (WHERE user_id=$1) < 10
            AND count(*) FILTER (WHERE user_id=$1 AND purpose=$2
                AND sent_at > clock_timestamp()-interval '2 minutes') = 0",
    )
    .bind(uid)
    .bind(purpose)
    .execute(&mut **tx)
    .await?;
    if result.rows_affected() != 1 {
        return Err(BUSY);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Code {
    code: String,
}

pub(super) async fn verify(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Code>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE users SET email_verified=true WHERE id=$1 AND contact_email IS NOT NULL RETURNING id")
        .bind(user.id).fetch_optional(&mut *tx).await?.ok_or(EXPIRED)?;
    user.lock_device(&mut tx).await?;
    consume(&mut tx, user.id, "verify", &body.code).await?;
    activity::record(&mut tx, user.id, "Verified email").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn consume(tx: &mut Tx, uid: Uuid, purpose: &str, code: &str) -> ApiResult<()> {
    sqlx::query("DELETE FROM account_codes WHERE user_id=$1 AND purpose=$2 AND digest=$3 AND expires>clock_timestamp() RETURNING user_id")
        .bind(uid).bind(purpose).bind(digest(code.trim())).fetch_optional(&mut **tx).await?.ok_or(EXPIRED)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reset {
    code: String,
    replacement: String,
}

pub(super) async fn reset(
    State(state): State<AppState>,
    Json(body): Json<Reset>,
) -> ApiResult<StatusCode> {
    let code = body.code.trim();
    if state.mail.is_none() || code.len() != 64 {
        return Err(EXPIRED);
    }
    // Check the opaque code before allocating an Argon2 job. Recheck after
    // locking the account to serialize against login, email and password changes.
    let uid:Uuid=sqlx::query_scalar("SELECT user_id FROM account_codes WHERE digest=$1 AND purpose='reset' AND expires>clock_timestamp()")
        .bind(digest(code)).fetch_optional(&state.pool).await?.ok_or(EXPIRED)?;
    let permit = Arc::clone(&state.login)
        .try_acquire_owned()
        .map_err(|_| BUSY)?;
    let encoded = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash(&body.replacement)
    })
    .await
    .map_err(|_| BUSY)??;
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 AND email_verified FOR NO KEY UPDATE")
        .bind(uid)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(EXPIRED)?;
    consume(&mut tx, uid, "reset", code).await?;
    password::replace(tx, uid, &encoded, false).await?;
    Ok(StatusCode::NO_CONTENT)
}
