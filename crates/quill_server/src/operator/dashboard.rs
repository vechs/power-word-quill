//! Isolated loopback process. No application sessions, library routes or media client.
use crate::{ApiError, ApiResult, DENIED, INVALID, MISSING, security};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, Response},
    routing::{get, post},
};
use futures_util::future::join_all;
use quill_config as env;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{net::SocketAddr, sync::Arc, time::Duration};
use uuid::Uuid;

struct Console {
    pool: PgPool,
    support: bool,
    digest: [u8; 32],
    origin: String,
    pools: Vec<(String, url::Url)>,
    client: reqwest::Client,
}

fn endpoint(raw: &str) -> Result<url::Url, &'static str> {
    let mut url = url::Url::parse(raw).map_err(|_| "Invalid operator pool")?;
    if url.host().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !(url.scheme() == "https"
            || url.scheme() == "http" && matches!(url.host_str(), Some("127.0.0.1" | "[::1]")))
    {
        return Err("Use HTTPS or a loopback pool URL");
    }
    if !url.path().ends_with('/') {
        url.path_segments_mut()
            .map_err(|_| "Invalid pool path")?
            .push("");
    }
    Ok(url)
}

pub(crate) fn configured_pools() -> Result<Vec<(String, url::Url)>, &'static str> {
    let mut pools = Vec::new();
    for entry in env::var("PWQ_OPERATOR_POOLS")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
    {
        let (name, url) = entry.split_once('=').ok_or("Expected pool=URL")?;
        if pools.len() >= 12
            || name.is_empty()
            || name.len() > 32
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err("Invalid operator pool name or count");
        }
        pools.push((name.to_owned(), endpoint(url)?));
    }
    Ok(pools)
}

pub(crate) async fn serve(pool: PgPool) -> Result<(), Box<dyn std::error::Error>> {
    let addr: SocketAddr = env::var("PWQ_OPERATOR_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8810".into())
        .parse()?;
    let digest = env::var("PWQ_OPERATOR_KEY_SHA256")?;
    if !addr.ip().is_loopback()
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Set a loopback listener and operator key digest".into());
    }
    let restricted: bool = sqlx::query_scalar(
        "SELECT (pg_has_role(current_user,'pwq_operator','USAGE') OR pg_has_role(current_user,'pwq_observer','USAGE'))
        AND NOT EXISTS(SELECT FROM pg_class c JOIN pg_namespace n ON c.relnamespace=n.oid
          WHERE n.nspname IN ('public','cloud','pwq_ops') AND c.relkind IN ('r','p','v','m')
          AND (has_any_column_privilege(current_user,c.oid,'SELECT,INSERT,UPDATE,REFERENCES')
            OR has_table_privilege(current_user,c.oid,'DELETE,TRUNCATE,TRIGGER')))
        AND has_function_privilege('pwq_ops.overview()','EXECUTE')",
    )
    .fetch_one(&pool)
    .await?;
    if !restricted {
        return Err("Use a dedicated operator database login without table grants".into());
    }
    let support: bool = sqlx::query_scalar(
        "SELECT pg_has_role(session_user,'pwq_operator','USAGE')
        AND has_function_privilege('pwq_ops.support(text,uuid,uuid,bigint,bigint)','EXECUTE')",
    )
    .fetch_one(&pool)
    .await?;
    let pools = configured_pools()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let addr = listener.local_addr()?;
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16)?;
    }
    let state = Arc::new(Console {
        pool,
        support,
        digest: bytes,
        origin: format!("http://{addr}"),
        pools,
        client: reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()?,
    });
    let app = Router::new()
        .route("/logo.svg", get(crate::app_logo))
        .route("/", get(|| async { Html(include_str!("index.html")) }))
        .route(
            "/console.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("index.css"),
                )
            }),
        )
        .route(
            "/console.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("index.js"),
                )
            }),
        )
        .route("/action", post(action))
        .with_state(state)
        .layer(DefaultBodyLimit::max(2048));
    // The console never inherits application CORS origins or remote relay targets.
    let app = security::configure(security::limit(app, 500, 40)?, "")?
        .layer(axum::middleware::map_response(console_headers));
    println!("Operator dashboard on {addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(crate::shutdown())
    .await?;
    Ok(())
}

async fn console_headers(mut response: Response) -> Response {
    // Firefox needs same-origin referrers for its POST Origin header.
    let headers = response.headers_mut();
    headers.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("same-origin"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY,header::HeaderValue::from_static(
        "default-src 'none'; img-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    ));
    response
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    op: String,
    workspace: Option<Uuid>,
    target: Option<Uuid>,
    prior: Option<i64>,
    cap: Option<i64>,
    username: Option<String>,
    confirm: Option<String>,
    plugin: Option<String>,
}

async fn action(
    State(console): State<Arc<Console>>,
    headers: HeaderMap,
    Json(a): Json<Action>,
) -> ApiResult<Json<Value>> {
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(DENIED)?;
    if key.len() < 32
        || key.len() > 256
        || <[u8; 32]>::from(Sha256::digest(key.as_bytes())) != console.digest
        || headers.get(header::ORIGIN).and_then(|h| h.to_str().ok())
            != Some(console.origin.as_str())
    {
        return Err(DENIED);
    }
    let op = a.op.as_str();
    if op != "overview" && !console.support {
        return Err(DENIED);
    }
    if matches!(op, "pause-plugin" | "resume-plugin") {
        let id = a
            .plugin
            .as_deref()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 48
                    && s.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                    })
            })
            .ok_or(INVALID)?;
        if a.confirm.as_deref() != Some(op)
            || a.target.is_some()
            || a.workspace.is_some()
            || a.username.is_some()
            || a.cap.is_some()
            || a.prior.is_some()
        {
            return Err(INVALID);
        }
        // The function enforces optional status atomically, including for stale controls.
        let changed: bool = sqlx::query_scalar("SELECT public.pwq_plugin_pause($1,$2)")
            .bind(id)
            .bind(op == "pause-plugin")
            .fetch_one(&console.pool)
            .await?;
        if !changed {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Check plugin status before trying again",
            ));
        }
        return Ok(Json(json!({"affected":1})));
    }
    if a.plugin.is_some() {
        return Err(INVALID);
    }
    let valid = match op {
        "overview" | "recovery" => a.workspace.is_none() && a.target.is_none(),
        "account" | "revoke" => a.workspace.is_none() && a.target.is_some(),
        "workspace" | "limit" => a.workspace.is_some() && a.target.is_none(),
        "campaign" | "invites" | "sweep" => a.workspace.is_some() && a.target.is_some(),
        _ => false,
    };
    if !valid
        || matches!(op, "limit" | "revoke" | "invites" | "sweep" | "recovery")
            && a.confirm.as_deref() != Some(op)
        || op == "limit"
            && !a
                .cap
                .is_some_and(|cap| (0..=9_007_199_254_740_991).contains(&cap))
    {
        return Err(INVALID);
    }
    let mut data: Value = if op == "overview" {
        sqlx::query_scalar("SELECT pwq_ops.overview()")
            .fetch_one(&console.pool)
            .await?
    } else {
        sqlx::query_scalar::<_, Option<Value>>("SELECT pwq_ops.support($1,$2,$3,$4,$5)")
            .bind(op)
            .bind(a.workspace)
            .bind(a.target)
            .bind(a.prior)
            .bind(a.cap)
            .fetch_one(&console.pool)
            .await?
            .ok_or(MISSING)?
    };
    if data.get("conflict").is_some() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Refresh the workspace before changing its limit",
        ));
    }
    if op == "overview" {
        data["support"] = json!(console.support);
        // An independently upgraded dashboard remains usable until the writer
        // and restricted operator grants are current. Never expose SQL details.
        data["plugins"] = sqlx::query_scalar::<_, Value>("SELECT public.pwq_plugin_status()")
            .fetch_one(&console.pool)
            .await
            .unwrap_or(Value::Null);
        data["configuration"] = tokio::task::spawn_blocking(configuration)
            .await
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        if quill_config::var_os("PWQ_PF2E_CACHE").is_some() {
            data["catalogue"] = tokio::task::spawn_blocking(crate::wizard::templates::review_queue)
                .await
                .unwrap_or(Value::Null);
        }
        let client = &console.client;
        data["pools"] = Value::Array(
            join_all(console.pools.iter().map(|(name, url)| async move {
                let ready = match url.join("/ready") {
                    Ok(endpoint) => client
                        .get(endpoint)
                        .send()
                        .await
                        .is_ok_and(|r| r.status() == StatusCode::NO_CONTENT),
                    Err(_) => false,
                };
                json!({"name":name,"ready":ready})
            }))
            .await,
        );
    }
    if op == "recovery" {
        let user = a
            .username
            .filter(|u| !u.is_empty() && u.len() <= 128)
            .ok_or(INVALID)?;
        let url = console
            .pools
            .first()
            .ok_or(INVALID)?
            .1
            .join("api/v1/recovery")
            .map_err(|_| INVALID)?;
        let result = console
            .client
            .post(url)
            .header(header::CONTENT_TYPE, "application/json")
            .body(json!({"username":user}).to_string())
            .send()
            .await;
        if !result.is_ok_and(|r| r.status() == StatusCode::NO_CONTENT) {
            return Err(ApiError(
                StatusCode::SERVICE_UNAVAILABLE,
                "Recovery unavailable",
            ));
        }
    }
    Ok(Json(data))
}

/// Read an optional redacted deployment snapshot. Reproject booleans here
/// so even a misdirected mount cannot echo a path, key or arbitrary value.
fn configuration() -> Option<Value> {
    use std::io::Read;
    let file = std::fs::File::open(env::var_os("PWQ_OPERATOR_CONFIG_REPORT")?).ok()?;
    let data: Vec<Value> = serde_json::from_reader(file.take(128 * 1024)).ok()?;
    let flag = |name: &str| {
        data.iter().find(|e| e["name"] == name).is_some_and(|e| {
            e["value"]
                .as_bool()
                .or_else(|| e["configured"].as_bool())
                .unwrap_or(false)
        })
    };
    if !flag("PWQ_DATABASE_URL") {
        return None;
    }
    let mut rows = Vec::new();
    let mut feature = |name: &str, keys: &[&str]| {
        let missing: Vec<_> = keys.iter().copied().filter(|k| !flag(k)).collect();
        let status = if missing.is_empty() {
            "Configured"
        } else if missing.len() == keys.len() {
            "Off"
        } else {
            "Incomplete"
        };
        rows.push(json!({"name":name,"status":status,"missing":missing}));
    };
    for (label, prefix) in [
        ("Discord", "DISCORD"),
        ("Google", "GOOGLE"),
        ("Facebook", "FACEBOOK"),
        ("OpenID Connect", "OIDC"),
    ] {
        let id = format!("PWQ_{prefix}_CLIENT_ID");
        let secret = format!("PWQ_{prefix}_CLIENT_SECRET");
        let mut keys = vec![id.as_str(), secret.as_str()];
        if flag(&id) || flag(&secret) {
            keys.push("PWQ_PUBLIC_ORIGIN");
        }
        if prefix == "OIDC" {
            keys.push("PWQ_OIDC_ISSUER");
        }
        feature(label, &keys);
    }
    let mut mail = vec!["PWQ_SMTP_HOST", "PWQ_SMTP_FROM"];
    if mail.iter().any(|k| flag(k)) {
        mail.push("PWQ_PUBLIC_ORIGIN");
    }
    if flag("PWQ_SMTP_USERNAME") || flag("PWQ_SMTP_PASSWORD") {
        mail.extend(["PWQ_SMTP_USERNAME", "PWQ_SMTP_PASSWORD"]);
    }
    feature("Email", &mail);
    feature("Authenticator", &["PWQ_MFA_KEY_FILE"]);
    feature("Invitation required", &["PWQ_REQUIRE_INVITATION"]);
    feature("Public handouts", &["PWQ_PUBLIC_HANDOUTS"]);
    feature("S3 media", &["PWQ_S3_BUCKET"]);
    feature("Metrics", &["PWQ_METRICS_LISTEN"]);
    feature("PF2e index", &["PWQ_PF2E_CACHE"]);
    feature(
        "Managed relay",
        &[
            "PWQ_MANAGED_RELAY_TOKEN",
            "PWQ_MANAGED_RELAY_ORIGIN",
            "PWQ_RELAY_ORIGINS",
        ],
    );
    feature(
        "Managed inference",
        &["PWQ_MANAGED_WORKER_TOKEN", "PWQ_INFERENCE_REGION"],
    );
    feature("Announcements", &["PWQ_EXTENSIONS_FILE"]);
    Some(Value::Array(rows))
}
