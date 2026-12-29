//! Password sign-in second factor. Independent provider logins rely on their IdP.
use super::*;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use totp_rs::{Builder, Secret};

const BAD_FACTOR: ApiError = ApiError(
    StatusCode::FORBIDDEN,
    "Use a fresh authenticator or unused recovery code.",
);
const UNAVAILABLE: ApiError = ApiError(
    StatusCode::SERVICE_UNAVAILABLE,
    "Authenticator unavailable. Contact your server operator.",
);

pub(crate) fn factor_key() -> Result<Option<Arc<LessSafeKey>>, &'static str> {
    let Some(path) = env::var_os("PWQ_MFA_KEY_FILE").filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let raw = std::fs::read(path).map_err(|_| "Cannot read PWQ_MFA_KEY_FILE")?;
    let key = UnboundKey::new(&AES_256_GCM, &raw)
        .map_err(|_| "PWQ_MFA_KEY_FILE needs exactly 32 random bytes")?;
    Ok(Some(Arc::new(LessSafeKey::new(key))))
}

pub(super) async fn status(State(state): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let remaining:Option<i32>=sqlx::query_scalar("SELECT cardinality(recovery) FROM password_factors WHERE user_id=$1 AND pending_until IS NULL")
        .bind(user.id).fetch_optional(&mut *tx).await?;
    Ok(Json(
        json!({"available":state.factor_key.is_some(),"active":remaining.is_some(),"remaining":remaining}),
    ))
}

pub(super) async fn enrol(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<password::Confirm>,
) -> ApiResult<Json<Value>> {
    let key = state.factor_key.as_ref().ok_or(UNAVAILABLE)?;
    let previous = password::verify(&state, &user, body.current).await?;
    let mut tx = password::lock_account(&state.pool, &user, &previous).await?;
    let mut seed = [0u8; 20];
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut seed);
    OsRng.fill_bytes(&mut nonce);
    let mut payload = seed.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(user.id.as_bytes()),
        &mut payload,
    )
    .map_err(|_| UNAVAILABLE)?;
    payload.extend_from_slice(&nonce);
    let codes: Vec<_> = (0..8).map(|_| secret()[..32].to_owned()).collect();
    sqlx::query("INSERT INTO password_factors(user_id,sealed,recovery,pending_until) VALUES ($1,$2,$3,clock_timestamp()+interval '10 minutes')
        ON CONFLICT(user_id) DO UPDATE SET sealed=excluded.sealed,recovery=excluded.recovery,pending_until=excluded.pending_until
        WHERE password_factors.pending_until IS NOT NULL RETURNING user_id")
        .bind(user.id).bind(payload).bind(codes.iter().map(|s|digest(s)).collect::<Vec<_>>())
        .fetch_optional(&mut *tx).await?.ok_or(DENIED)?;
    tx.commit().await?;
    Ok(Json(
        json!({"setup":Secret::from(seed.as_slice()).to_base32(),"recovery":codes}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    current: String,
    factor: String,
}

pub(super) async fn confirm(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Proof>,
) -> ApiResult<StatusCode> {
    update(&state, &user, body, true).await
}
pub(super) async fn disable(
    State(state): State<AppState>,
    user: User,
    Json(body): Json<Proof>,
) -> ApiResult<StatusCode> {
    update(&state, &user, body, false).await
}

async fn update(state: &AppState, user: &User, body: Proof, enable: bool) -> ApiResult<StatusCode> {
    let previous = password::verify(state, user, body.current).await?;
    let mut tx = password::lock_account(&state.pool, user, &previous).await?;
    check(state, &mut tx, user.id, &body.factor, enable).await?;
    if !enable {
        sqlx::query("DELETE FROM password_factors WHERE user_id=$1 AND pending_until IS NULL RETURNING user_id")
            .bind(user.id).fetch_optional(&mut *tx).await?.ok_or(BAD_FACTOR)?;
    }
    password::revoke_sessions(&mut tx, user.id, Some(user.device)).await?;
    activity::record(
        &mut tx,
        user.id,
        if enable {
            "Enabled password second factor"
        } else {
            "Disabled password second factor"
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// Caller owns the user row lock and has verified the password. Failed
// proofs roll back the password attempt reset, preserving the login throttle.
pub(super) async fn check(
    state: &AppState,
    tx: &mut Tx,
    uid: Uuid,
    factor: &str,
    enabling: bool,
) -> ApiResult<()> {
    let row:Option<(Vec<u8>,i64)>=sqlx::query_as("SELECT sealed,last_step FROM password_factors
        WHERE user_id=$1 AND CASE WHEN $2 THEN pending_until>clock_timestamp() ELSE pending_until IS NULL END FOR UPDATE")
        .bind(uid).bind(enabling).fetch_optional(&mut **tx).await?;
    let Some((mut sealed, last)) = row else {
        return if enabling { Err(BAD_FACTOR) } else { Ok(()) };
    };
    let factor = factor.trim();
    if !enabling && factor.len() == 32 {
        sqlx::query("UPDATE password_factors SET recovery=array_remove(recovery,$2) WHERE user_id=$1 AND $2=ANY(recovery) RETURNING user_id")
            .bind(uid).bind(digest(factor)).fetch_optional(&mut **tx).await?.ok_or(BAD_FACTOR)?;
        activity::record(tx, uid, "Used recovery code").await?;
        return Ok(());
    }
    if factor.len() != 6 || !factor.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD_FACTOR);
    }
    let key = state.factor_key.as_ref().ok_or(UNAVAILABLE)?;
    let (payload, nonce) = sealed.split_at_mut_checked(36).ok_or(UNAVAILABLE)?;
    let secret = key
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce).map_err(|_| UNAVAILABLE)?,
            Aad::from(uid.as_bytes()),
            payload,
        )
        .map_err(|_| UNAVAILABLE)?;
    let totp = Builder::new()
        .with_secret(Secret::from(&*secret))
        .build()
        .map_err(|_| UNAVAILABLE)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| UNAVAILABLE)?;
    let step = totp
        .check(factor, now.as_secs())
        .and_then(|s| i64::try_from(s).ok())
        .filter(|n| *n > last)
        .ok_or(BAD_FACTOR)?;
    sqlx::query("UPDATE password_factors SET last_step=$2,pending_until=NULL WHERE user_id=$1")
        .bind(uid)
        .bind(step)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
