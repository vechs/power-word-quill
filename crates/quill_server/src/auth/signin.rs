//! Short-lived, one-use app and browser sign-ins. Only the requester knows the verifier.
use super::*;
use axum::{extract::Query, http::HeaderMap, response::Redirect};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Serialize;
use url::Url;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/browser/providers", get(browser_providers))
        .route("/browser/oauth/{provider}", post(browser_oauth))
        .route("/browser/qr", post(browser_qr))
        .route("/browser/exchange", post(browser_exchange))
        .route("/native/qr", post(request_qr))
        .route("/native/approve", post(approve))
        .route("/native/exchange", post(exchange))
        .route("/oauth/choose", get(choose))
        .route("/oauth/providers", get(providers))
        .route("/oauth/link/{provider}", post(link).delete(unlink))
        .route("/oauth/start/{provider}", get(start))
        .route("/oauth/callback/{provider}", get(callback))
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Platform {
    Desktop,
    Android,
}
impl Platform {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Desktop => "PWQ Desktop",
            Self::Android => "PWQ Android",
        }
    }
}

fn valid(value: &str) -> bool {
    value.len() == 43 && B64.decode(value).is_ok_and(|b| b.len() == 32)
}

#[derive(Deserialize)]
struct Request {
    challenge: String,
}
async fn request_qr(State(s): State<AppState>, Json(req): Json<Request>) -> ApiResult<Json<Value>> {
    create_qr(&s, req, None).await
}

#[derive(Deserialize)]
struct BrowserQr {
    origin: String,
    challenge: String,
}

async fn browser_qr(
    State(s): State<AppState>,
    Json(req): Json<BrowserQr>,
) -> ApiResult<Json<Value>> {
    // A no-referrer policy can suppress the Origin header. This value only
    // identifies the server in the QR payload. Never contact or redirect to it.
    let origin = req.origin.as_str();
    let url = Url::parse(origin).map_err(|_| INVALID)?;
    if origin.len() > 512
        || url.origin().ascii_serialization() != origin
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
    {
        return Err(INVALID);
    }
    create_qr(
        &s,
        Request {
            challenge: req.challenge,
        },
        Some(&format!("{origin}{}", crate::portal::base())),
    )
    .await
}

async fn create_qr(s: &AppState, req: Request, origin: Option<&str>) -> ApiResult<Json<Value>> {
    if !valid(&req.challenge) {
        return Err(INVALID);
    }
    let id = Uuid::new_v4();
    sqlx::query("DELETE FROM desktop_requests WHERE expires<=now()")
        .execute(&s.pool)
        .await?;
    if sqlx::query("INSERT INTO desktop_requests(id,challenge,browser) SELECT $1,$2,$3 WHERE (SELECT count(*) FROM desktop_requests)<4096")
        .bind(id).bind(req.challenge).bind(origin.is_some()).execute(&s.pool).await?.rows_affected()==0 {return Err(BUSY);}
    if let Some(origin) = origin {
        let code =
            qrcode::QrCode::new(format!("pwq-desktop-v1|{origin}|{id}")).map_err(|_| INVALID)?;
        let pixels: String = code
            .to_colors()
            .into_iter()
            .map(|v| if v == qrcode::Color::Dark { '1' } else { '0' })
            .collect();
        return Ok(Json(json!({"id":id,"width":code.width(),"pixels":pixels})));
    }
    Ok(Json(json!({"id":id})))
}

#[derive(Deserialize)]
struct Approval {
    id: Uuid,
}
async fn approve(
    State(s): State<AppState>,
    user: User,
    Json(req): Json<Approval>,
) -> ApiResult<StatusCode> {
    let mut tx = user.begin(&s.pool).await?;
    // A delegated desktop must never form a chain of additional grants.
    if sqlx::query("UPDATE desktop_requests SET approver=$1 WHERE id=$2 AND approver IS NULL AND expires>clock_timestamp()
        AND EXISTS(SELECT FROM devices WHERE id=$1 AND approved_by IS NULL AND NOT is_login)")
        .bind(user.device).bind(req.id).execute(&mut *tx).await?.rows_affected()!=1 {return Err(DENIED);}
    activity::record(&mut tx, user.id, "Approved QR sign-in").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
enum Exchange {
    Qr { id: Uuid, verifier: String },
    Oauth { code: String, verifier: String },
}

async fn exchange(State(s): State<AppState>, Json(req): Json<Exchange>) -> ApiResult<Json<Value>> {
    redeem(&s, req, false).await
}

async fn browser_exchange(
    State(s): State<AppState>,
    Json(req): Json<Exchange>,
) -> ApiResult<Json<Value>> {
    redeem(&s, req, true).await
}

async fn redeem(s: &AppState, req: Exchange, browser: bool) -> ApiResult<Json<Value>> {
    let mut tx = s.pool.begin().await?;
    let device = match req {
        Exchange::Qr { id, verifier } => {
            // Lock parent first, in the same order as approval and revocation.
            let hash = B64.encode(digest(&verifier));
            let parent:Option<Uuid>=sqlx::query_scalar("SELECT approver FROM desktop_requests WHERE id=$1 AND challenge=$2 AND browser=$3 AND expires>now()")
                .bind(id).bind(&hash).bind(browser).fetch_optional(&mut *tx).await?.ok_or(UNAUTH)?;
            let Some(parent) = parent else {
                return Ok(Json(json!({"pending":true})));
            };
            // Delegation cannot upgrade a manual or pre-migration token. Read
            // its capability under the same lock that pins the parent's expiry.
            let (uid, parent_sync): (Uuid, bool) = sqlx::query_as(
                "SELECT user_id,native_sync FROM devices WHERE id=$1 AND expires>clock_timestamp()
                 AND approved_by IS NULL AND NOT is_login FOR SHARE",
            )
            .bind(parent)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(UNAUTH)?;
            sqlx::query("DELETE FROM desktop_requests WHERE id=$1 AND challenge=$2 AND approver=$3 AND expires>clock_timestamp() RETURNING id")
                .bind(id).bind(hash).bind(parent).fetch_one(&mut *tx).await?;
            let label = if browser {
                "PWQ Browser (QR)"
            } else {
                "PWQ Desktop (QR)"
            };
            let issued =
                make_device(&mut tx, uid, label, DeviceGrant::qr(browser, parent_sync)).await?;
            sqlx::query("UPDATE devices SET approved_by=$1,browser_qr=$3,expires=least(expires,(SELECT expires FROM devices WHERE id=$1),CASE WHEN $3 THEN now()+interval '12 hours' ELSE expires END) WHERE id=$2")
                .bind(parent).bind(issued["id"].as_str().and_then(|id|Uuid::parse_str(id).ok()).ok_or(INVALID)?).bind(browser).execute(&mut *tx).await?;
            activity::record(&mut tx, uid, "QR sign-in").await?;
            issued
        }
        Exchange::Oauth { code, verifier } => {
            let (uid,label):(Uuid,String)=sqlx::query_as("DELETE FROM oauth_grants WHERE code=$1 AND challenge=$2 AND platform <> 'Wizard' AND (platform='Browser')=$3 AND expires>clock_timestamp() RETURNING user_id,platform")
                .bind(digest(&code)).bind(B64.encode(digest(&verifier))).bind(browser).fetch_optional(&mut *tx).await?.ok_or(UNAUTH)?;
            let issued =
                make_device(&mut tx, uid, &label, DeviceGrant::interactive(browser)).await?;
            activity::record(&mut tx, uid, "Provider sign-in").await?;
            issued
        }
    };
    tx.commit().await?;
    Ok(device)
}

mod providers;
use providers::{PROVIDERS, Provider};

async fn read_json<T: serde::de::DeserializeOwned>(req: reqwest::RequestBuilder) -> ApiResult<T> {
    let mut res = req.send().await.map_err(|_| BUSY)?;
    if !res.status().is_success() {
        return Err(UNAUTH);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| BUSY)? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| UNAUTH)
}

async fn browser_providers() -> Json<Value> {
    Json(json!({"enabled": enabled_providers()}))
}

fn enabled_providers() -> Vec<&'static str> {
    PROVIDERS
        .into_iter()
        .filter(|p| Provider::configured(p).is_some())
        .collect()
}

async fn providers(State(s): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&s.pool).await?;
    let linked: Vec<String> =
        sqlx::query_scalar("SELECT provider FROM oauth_identities WHERE user_id=$1")
            .bind(user.id)
            .fetch_all(&mut *tx)
            .await?;
    let enabled = enabled_providers();
    Ok(Json(json!({"enabled":enabled,"linked":linked})))
}

async fn unlink(
    State(s): State<AppState>,
    user: User,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.begin(&s.pool).await?;
    let removed = sqlx::query("DELETE FROM oauth_identities WHERE user_id=$1 AND provider=$2")
        .bind(user.id)
        .bind(name)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 1 {
        activity::record(&mut tx, user.id, "Unlinked provider").await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, Deserialize)]
struct Native {
    port: u16,
    state: String,
    challenge: String,
    platform: Platform,
    #[serde(default)]
    wizard: bool,
}
impl Native {
    fn validate(&self) -> ApiResult<()> {
        if self.port < 1024 || !valid(&self.state) || !valid(&self.challenge) {
            return Err(INVALID);
        }
        Ok(())
    }
}

async fn choose(Query(native): Query<Native>) -> ApiResult<Html<String>> {
    native.validate()?;
    let base = crate::portal::base();
    let mut html = format!(
        "<!doctype html><meta name=viewport content='width=device-width, initial-scale=1'><title>Sign in to Power Word Quill</title><link rel=stylesheet href={base}/style.css><main id=gate><section class=card><h1>Sign in to Power Word Quill</h1>",
    );
    let purpose = if native.wizard {
        html.push_str(
            "<p>Confirm your account for 15 minutes of campaign drafting on this device.</p>",
        );
        "&amp;wizard=true"
    } else {
        ""
    };
    let mut enabled = false;
    for provider in PROVIDERS
        .into_iter()
        .filter(|p| Provider::configured(p).is_some())
    {
        enabled = true;
        let label = providers::label(provider);
        let platform = match native.platform {
            Platform::Desktop => "desktop",
            Platform::Android => "android",
        };
        // Both fields are restricted to unpadded base64url by validate().
        html.push_str(&format!("<p class=actions><a href='{base}/api/v1/oauth/start/{provider}?port={}&amp;state={}&amp;challenge={}&amp;platform={platform}{purpose}'>Continue with {label}</a></p>",native.port,native.state,native.challenge));
    }
    html.push_str(if enabled {"Use an account previously linked in server Settings."} else {"This server has no OAuth providers configured. Return to the app to sign in with your password."});
    Ok(Html(html))
}

async fn link(
    State(s): State<AppState>,
    user: User,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    user.account()?;
    begin(&s, &name, Some(user), None).await
}
async fn start(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Query(native): Query<Native>,
) -> ApiResult<Response> {
    native.validate()?;
    begin(&s, &name, None, Some(json!(native))).await
}

async fn browser_oauth(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Json(req): Json<Request>,
) -> ApiResult<Response> {
    if !valid(&req.challenge) {
        return Err(INVALID);
    }
    begin(
        &s,
        &name,
        None,
        Some(json!({"browser_challenge":req.challenge})),
    )
    .await
}
async fn begin(
    s: &AppState,
    name: &str,
    user: Option<User>,
    native: Option<Value>,
) -> ApiResult<Response> {
    let provider = Provider::configured(name).ok_or(MISSING)?;
    let (state, browser, verifier) = (secret(), secret(), secret());
    let url = provider.authorize(&state, &verifier).await?;
    let mut tx = if let Some(u) = &user {
        u.begin(&s.pool).await?
    } else {
        s.pool.begin().await?
    };
    sqlx::query("DELETE FROM oauth_requests WHERE expires<=now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM oauth_grants WHERE expires<=now()")
        .execute(&mut *tx)
        .await?;
    if sqlx::query(
        "INSERT INTO oauth_requests(state,browser,provider,verifier,linking,native)
          SELECT $1,$2,$3,$4,$5,$6 WHERE (SELECT count(*) FROM oauth_requests)<4096",
    )
    .bind(digest(&state))
    .bind(digest(&browser))
    .bind(provider.binding())
    .bind(verifier)
    .bind(user.as_ref().map(|u| u.device))
    .bind(&native)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        != 1
    {
        return Err(BUSY);
    }
    tx.commit().await?;
    let cookie = format!(
        "__Host-pwq-{state}={browser}; Path=/; Max-Age=300; HttpOnly; SameSite=Lax; Secure"
    );
    let response = if user.is_some()
        || native
            .as_ref()
            .is_some_and(|v| v.get("browser_challenge").is_some())
    {
        Json(json!({"url":url.as_str()})).into_response()
    } else {
        Redirect::to(url.as_str()).into_response()
    };
    Ok(([(header::SET_COOKIE, cookie)], response).into_response())
}

#[derive(Deserialize)]
struct Callback {
    state: String,
    code: String,
}
pub(super) fn provider_binding() -> Option<String> {
    Some(Provider::configured("oidc")?.binding())
}

async fn callback(
    State(s): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Query(cb): Query<Callback>,
) -> ApiResult<Response> {
    let provider = Provider::configured(&name).ok_or(MISSING)?;
    if cb.state.len() != 64 || !cb.state.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(INVALID);
    }
    let prefix = format!("__Host-pwq-{}=", cb.state);
    let browser = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|part| part.trim().strip_prefix(&prefix))
        .ok_or(DENIED)?;
    let (verifier,device,native):(String,Option<Uuid>,Option<Value>)=sqlx::query_as(
        "DELETE FROM oauth_requests WHERE state=$1 AND browser=$2 AND provider=$3 AND expires>clock_timestamp() RETURNING verifier,linking,native")
        .bind(digest(&cb.state)).bind(digest(browser)).bind(provider.binding()).fetch_optional(&s.pool).await?.ok_or(DENIED)?;
    let subject = provider.identify(&cb.code, &verifier, &cb.state).await?;
    let response = finish(&s.pool, &name, &subject, device, native).await?;
    let clear = format!("{prefix}; Path=/; Max-Age=0; HttpOnly; SameSite=Lax; Secure");
    Ok(([(header::SET_COOKIE, clear)], response).into_response())
}

async fn finish(
    pool: &PgPool,
    name: &str,
    identity: &providers::Identity,
    device: Option<Uuid>,
    native: Option<Value>,
) -> ApiResult<Response> {
    let subject = &identity.subject;
    let mut tx = pool.begin().await?;
    if let Some(device) = device {
        let uid:Uuid=sqlx::query_scalar("SELECT user_id FROM devices WHERE id=$1 AND is_login AND expires>clock_timestamp() FOR SHARE")
            .bind(device).fetch_optional(&mut *tx).await?.ok_or(DENIED)?;
        sqlx::query("INSERT INTO oauth_identities(provider,subject,user_id) VALUES($1,$2,$3)")
            .bind(name)
            .bind(subject)
            .bind(uid)
            .execute(&mut *tx)
            .await?;
        activity::record(&mut tx, uid, "Linked provider").await?;
        tx.commit().await?;
        return Ok(Html(format!(
            "Account linked. Return to Power Word Quill to sign in. <a href='{}/'>Library</a>",
            crate::portal::base()
        ))
        .into_response());
    }
    let destination = native.ok_or(INVALID)?;
    let (challenge, label, native) = if let Some(proof) = destination["browser_challenge"].as_str()
    {
        if !valid(proof) {
            return Err(INVALID);
        }
        (proof.to_owned(), "Browser", None)
    } else {
        let native: Native = serde_json::from_value(destination).map_err(|_| INVALID)?;
        native.validate()?;
        (
            native.challenge.clone(),
            if native.wizard {
                "Wizard"
            } else {
                native.platform.label()
            },
            Some(native),
        )
    };
    let code = secret();
    let matched:Option<Uuid>=sqlx::query_scalar("INSERT INTO oauth_grants(code,challenge,platform,provider,subject,user_id)
        SELECT $1,$2,$3,provider,subject,user_id FROM oauth_identities WHERE provider=$4 AND subject=$5 FOR SHARE RETURNING user_id")
        .bind(digest(&code)).bind(challenge).bind(label).bind(name).bind(subject).fetch_optional(&mut *tx).await?;
    let Some(uid) = matched else {
        if native.is_none() {
            return Ok(
                Redirect::to(&format!("{}/#signin=unlinked", crate::portal::base()))
                    .into_response(),
            );
        }
        return Ok(Html(format!("Sign in to the <a href='{}/'>PWQ Server library</a> with your password and link this provider in Settings first.",crate::portal::base())).into_response());
    };
    if name == "oidc" {
        hints::refresh(&mut tx, uid, &identity.groups, identity.expiry).await?;
    }
    tx.commit().await?;
    let Some(native) = native else {
        // Only a short-lived grant is returned. Never include a bearer token
        // or invitation in the provider redirect or the HTTP request target.
        return Ok(
            Redirect::to(&format!("{}/#signin={code}", crate::portal::base())).into_response(),
        );
    };
    Ok(Redirect::to(&format!(
        "http://127.0.0.1:{}/pwq/callback?state={}&code={code}",
        native.port, native.state
    ))
    .into_response())
}
