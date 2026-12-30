//! Foreground native design only. A lease is deliberately not a device,
//! account session, relay credential or MCP key.
use super::*;

pub(super) async fn issue(
    State(state): State<AppState>,
    device: User,
    Json(body): Json<Credentials>,
) -> ApiResult<Json<Value>> {
    if device.login {
        return Err(DENIED);
    }
    // Check the account before spending a password attempt or consuming MFA.
    let name = username(&body.username)?;
    sqlx::query(
        "SELECT 1 FROM users u JOIN devices d ON d.user_id=u.id
        WHERE u.id=$1 AND d.id=$2 AND u.username=$3 AND NOT d.browser_qr",
    )
    .bind(device.id)
    .bind(device.device)
    .bind(&name)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(UNAUTH)?;
    let (uid, mut tx) = verify_login(&state, body, Some(device.id)).await?;
    let token = secret();
    // Recheck and lock the parent after the password and second factor.
    let expires_in: i32 = sqlx::query_scalar(
        "INSERT INTO native_wizard_sessions(device,digest,expires)
        SELECT id,$3,LEAST(expires,clock_timestamp()+interval '15 minutes')
        FROM devices WHERE id=$1 AND user_id=$2 AND NOT is_login AND NOT browser_qr
        AND expires>clock_timestamp()+interval '1 second' FOR UPDATE
        ON CONFLICT (device) DO UPDATE SET digest=EXCLUDED.digest, expires=EXCLUDED.expires
        RETURNING ceil(extract(epoch FROM expires-clock_timestamp()))::integer",
    )
    .bind(device.device)
    .bind(uid)
    .bind(digest(&token))
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(UNAUTH)?;
    activity::record(&mut tx, uid, "App password sign-in").await?;
    tx.commit().await?;
    Ok(Json(json!({"token":token,"expires_in":expires_in})))
}

/// Only draft handlers and lease revocation extract this credential.
pub(crate) struct WizardUser(Vec<u8>);

impl FromRequestParts<AppState> for WizardUser {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> ApiResult<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .filter(|s| s.len() == 64)
            .ok_or(UNAUTH)?;
        Ok(Self(digest(token)))
    }
}

impl WizardUser {
    pub(crate) async fn begin(&self, pool: &PgPool) -> ApiResult<(Tx, User)> {
        let mut tx = pool.begin().await?;
        let login:Option<(Uuid,Uuid,bool)>=sqlx::query_as(
            "SELECT user_id,id,is_login FROM devices WHERE digest=$1 AND expires>clock_timestamp() FOR SHARE")
            .bind(&self.0).fetch_optional(&mut *tx).await?;
        let user = if let Some((id, device, login)) = login {
            let user = User { id, device, login };
            user.account()?;
            user
        } else {
            let (id,device)=sqlx::query_as(
                "SELECT d.user_id,d.id FROM native_wizard_sessions w JOIN devices d ON d.id=w.device
                 WHERE w.digest=$1 AND NOT d.is_login AND NOT d.browser_qr
                 AND LEAST(w.expires,d.expires)>clock_timestamp() FOR SHARE OF d,w")
                .bind(&self.0).fetch_optional(&mut *tx).await?.ok_or(UNAUTH)?;
            User {
                id,
                device,
                login: false,
            }
        };
        Ok((tx, user))
    }
}

pub(super) async fn close(
    State(state): State<AppState>,
    credential: WizardUser,
) -> ApiResult<StatusCode> {
    sqlx::query("DELETE FROM native_wizard_sessions WHERE digest=$1 RETURNING device")
        .bind(credential.0)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(UNAUTH)?;
    Ok(StatusCode::NO_CONTENT)
}
