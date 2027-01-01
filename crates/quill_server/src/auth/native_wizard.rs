//! Native clients use their signed-in device directly. The exchange and
//! revocation handlers below serve legacy clients only.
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
    let (_, tx) = verify_login(&state, body, Some(device.id)).await?;
    lease(tx, &device, "App password sign-in").await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proof {
    code: String,
    verifier: String,
}

/// A wizard callback must never issue a persistent device, even if redeemed
/// on the normal native exchange. Match the linked account inside the delete.
pub(super) async fn exchange(
    State(state): State<AppState>,
    device: User,
    Json(proof): Json<Proof>,
) -> ApiResult<Json<Value>> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    if device.login {
        return Err(DENIED);
    }
    if proof.code.len() != 64 || proof.verifier.len() != 43 {
        return Err(INVALID);
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "DELETE FROM oauth_grants WHERE code=$1 AND challenge=$2 AND user_id=$3
        AND platform='Wizard' AND expires>clock_timestamp() RETURNING user_id",
    )
    .bind(digest(&proof.code))
    .bind(URL_SAFE_NO_PAD.encode(digest(&proof.verifier)))
    .bind(device.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(UNAUTH)?;
    lease(tx, &device, "Provider sign-in").await
}

async fn lease(mut tx: Tx, device: &User, event: &'static str) -> ApiResult<Json<Value>> {
    let uid = device.id;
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
    activity::record(&mut tx, uid, event).await?;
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
            "SELECT user_id,id,is_login FROM devices WHERE digest=$1 AND expires>clock_timestamp() AND (is_login OR NOT browser_qr) FOR SHARE")
            .bind(&self.0).fetch_optional(&mut *tx).await?;
        let user = if let Some((id, device, login)) = login {
            User {
                id,
                device,
                login,
                metadata: false,
            }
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
                metadata: false,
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
