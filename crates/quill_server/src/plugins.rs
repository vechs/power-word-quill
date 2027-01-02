//! Versioned plugin registry. All external calls happen outside user transactions.
use super::*;
use axum::{extract::Path, routing::post};
use serde::Deserialize;
use std::sync::OnceLock;
mod backups;
mod delivery;
mod gateway;
mod guest;
mod manifest;
mod objects;
mod relay_grants;
use manifest::Binding;

static PLUGINS: OnceLock<Vec<Plugin>> = OnceLock::new();
static WORK: Semaphore = Semaphore::const_new(8);
pub(super) const UNAVAILABLE: ApiError =
    ApiError(StatusCode::SERVICE_UNAVAILABLE, "Plugin unavailable");
const STALE: ApiError = ApiError(
    StatusCode::CONFLICT,
    "Plugin or settings changed. Refresh and retry.",
);

struct Service {
    origin: String,
    key: String,
    verification: Option<String>,
    backup_key: Option<String>,
    client: reqwest::Client,
}
struct Plugin {
    id: String,
    name: String,
    version: String,
    runtime: String,
    required: bool,
    policy: bool,
    billing: bool,
    gateway: bool,
    backups: bool,
    remote: Option<Service>,
    wasm: Option<wasmi::Module>,
    transform: bool,
    subscriptions: Vec<String>,
    pages: Vec<manifest::Page>,
}
fn all() -> &'static [Plugin] {
    PLUGINS.get().map_or(&[], Vec::as_slice)
}

pub(super) fn gateway_enabled() -> bool {
    all().iter().any(|p| p.gateway)
}

pub(super) fn backups_enabled() -> bool {
    all().iter().any(|p| p.backups)
}

impl Service {
    async fn request(&self, path: &str, body: Option<&Value>) -> ApiResult<Value> {
        let url = format!("{}/v1/{path}", self.origin);
        let req = if let Some(data) = body {
            self.client
                .post(url)
                .header(header::CONTENT_TYPE, "application/json")
                .body(data.to_string())
        } else {
            self.client.get(url)
        };
        let mut response = req
            .bearer_auth(&self.key)
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        match response.status() {
            StatusCode::NO_CONTENT => return Ok(Value::Null),
            StatusCode::OK => (),
            StatusCode::CONFLICT => {
                return Err(ApiError(StatusCode::CONFLICT, "Operation already pending"));
            }
            StatusCode::BAD_REQUEST => return Err(INVALID),
            StatusCode::FORBIDDEN => return Err(DENIED),
            _ => return Err(UNAVAILABLE),
        }
        let mut bytes = Vec::new();
        while let Some(piece) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
            if piece.len() > 256 * 1024 - bytes.len() {
                return Err(UNAVAILABLE);
            }
            bytes.extend_from_slice(&piece);
        }
        serde_json::from_slice(&bytes).map_err(|_| UNAVAILABLE)
    }
}
impl Plugin {
    async fn healthy(&self) -> bool {
        match &self.remote {
            Some(s) => s.request("health", None).await.is_ok_and(|v| {
                v["status"] == "ok" && v["api"] == 1 && (!self.backups || v["backups"] == true)
            }),
            None => true,
        }
    }
    async fn active(&self, pool: &PgPool) -> ApiResult<()> {
        let yes:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM pwq_plugins.installed WHERE id=$1 AND version=$2 AND enabled AND NOT paused)")
            .bind(&self.id).bind(&self.version).fetch_one(pool).await?;
        if yes { Ok(()) } else { Err(UNAVAILABLE) }
    }
}
pub(super) fn check() -> Result<(), &'static str> {
    manifest::load().map(drop)
}
pub(super) async fn start(
    pool: &PgPool,
    stop: watch::Receiver<bool>,
) -> Result<(), Box<dyn std::error::Error>> {
    let plugins = manifest::load()?;
    let selected: bool = sqlx::query_scalar("SELECT public.pwq_policy_enabled()")
        .fetch_one(pool)
        .await?;
    if selected != plugins.iter().any(|p| p.policy) {
        return Err("Plugin provider and database policy mode disagree".into());
    }
    if plugins.is_empty() && env::var("PWQ_PLUGIN_REGISTRY").is_err() {
        if sqlx::query_scalar::<_, bool>("SELECT public.pwq_plugins_active()")
            .fetch_one(pool)
            .await?
        {
            return Err("Installed plugins require a registry. Disable entries explicitly before removing the registry.".into());
        }
        return Ok(());
    }
    let mut states = Vec::new();
    for p in &plugins {
        let ok = p.healthy().await;
        if p.required && !ok {
            return Err("Required plugin health check failed".into());
        }
        states.push(ok);
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(80818286)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE pwq_plugins.installed SET enabled=false WHERE enabled")
        .execute(&mut *tx)
        .await?;
    for (p, healthy) in plugins.iter().zip(states) {
        sqlx::query("INSERT INTO pwq_plugins.installed AS i(id,name,version,runtime,required,subscriptions,enabled,healthy)
            VALUES($1,$2,$3,$4,$5,$6,true,$7) ON CONFLICT(id) DO UPDATE SET
            name=excluded.name,version=excluded.version,runtime=excluded.runtime,required=excluded.required,
            subscriptions=excluded.subscriptions,enabled=true,healthy=excluded.healthy,checked=now(),paused=i.paused AND NOT excluded.required")
            .bind(&p.id).bind(&p.name).bind(&p.version).bind(&p.runtime).bind(p.required).bind(&p.subscriptions).bind(healthy).execute(&mut *tx).await?;
    }
    if selected {
        sqlx::query(
            "INSERT INTO pwq_plugins.refresh(account) SELECT id FROM users ON CONFLICT DO NOTHING",
        )
        .execute(&mut *tx)
        .await?;
        backups::configure(&mut tx, plugins.iter().find(|p| p.backups)).await?;
    }
    tx.commit().await?;
    PLUGINS
        .set(plugins)
        .map_err(|_| "Plugin registry already started")?;
    for p in all() {
        if p.backups {
            tokio::spawn(backups::run(p, pool.clone(), stop.clone()));
        }
        tokio::spawn(delivery::run(p, pool.clone(), stop.clone()));
    }
    Ok(())
}

pub(super) async fn refresh(pool: &PgPool, id: Uuid) {
    if let Some(p) = all().iter().find(|p| p.policy)
        && let Err(_e) = apply(pool, p, id).await
    {
        // Keep the last valid snapshot. PostgreSQL enforces expiry on growth.
        let _status = sqlx::query(
            "UPDATE pwq_plugins.installed SET healthy=false WHERE id=$1 AND version=$2",
        )
        .bind(&p.id)
        .bind(&p.version)
        .execute(pool)
        .await;
    }
}
async fn apply(pool: &PgPool, p: &Plugin, id: Uuid) -> ApiResult<()> {
    p.active(pool).await?;
    let snapshot = p
        .remote
        .as_ref()
        .ok_or(UNAVAILABLE)?
        .request("policy", Some(&json!({"account":id})))
        .await?;
    if !entitlements::valid_policy(&snapshot) {
        return Err(UNAVAILABLE);
    }
    let accepted=sqlx::query_scalar::<_,bool>("SELECT public.pwq_apply_policy($1,$2) FROM pwq_plugins.installed WHERE id=$3 AND version=$4 AND enabled AND NOT paused FOR SHARE")
        .bind(id).bind(snapshot).bind(&p.id).bind(&p.version).fetch_one(pool).await?;
    if !accepted {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

/// The same installed page set drives native discovery and browser capabilities.
#[derive(Default)]
pub(super) struct Presentation {
    items: Vec<Value>,
    provider: Option<&'static Plugin>,
}

impl Presentation {
    pub(super) fn billing(&self) -> bool {
        self.provider.is_some() || entitlements::legacy_billing()
    }

    pub(super) fn checkout(&self) -> bool {
        entitlements::legacy_billing() || self.provider.is_some_and(|p| p.supports(Binding::Offers))
    }

    pub(super) fn manage(&self) -> bool {
        entitlements::legacy_billing() || self.provider.is_some_and(|p| p.supports(Binding::Manage))
    }

    pub(super) fn attach(mut self, response: &mut Value) {
        // In plugin mode an empty array is authoritative. Older combined
        // installations need an explicit page when other plugins are installed.
        if self.items.is_empty() && !entitlements::policy() {
            return;
        }
        if entitlements::legacy_billing() {
            let mut id = String::from("pwq-legacy-billing");
            while self.items.iter().any(|item| item["id"] == id) {
                id.push('-');
            }
            self.items.push(json!({
                "id":id,"name":"PWQ","version":"1.0.0",
                "pages":[{"id":"plans","title":"Plans & usage","location":"account",
                    "component":"plan-comparison","icon":"credit-card","revision":0}]
            }));
        }
        response["plugins"] = Value::Array(self.items);
    }
}

impl Plugin {
    fn supports(&self, binding: Binding) -> bool {
        self.billing && self.pages.iter().any(|page| page.supports(binding))
    }
}

pub(super) async fn pages(tx: &mut auth::Tx, user: Uuid) -> ApiResult<Presentation> {
    let mut presentation = Presentation::default();
    if !all().iter().any(|p| !p.pages.is_empty()) {
        return Ok(presentation);
    }
    type Row = (String, String, Option<String>, Option<i64>, Option<Value>);
    let data:Vec<Row>=sqlx::query_as(
        "SELECT i.id,i.version,s.page,s.revision,s.settings FROM pwq_plugins.installed i LEFT JOIN pwq_plugins.preferences s ON
        i.id=s.plugin AND i.version=s.version AND s.account=$1 WHERE i.enabled AND NOT i.paused")
        .bind(user).fetch_all(&mut **tx).await?;
    for p in all().iter().filter(|p| !p.pages.is_empty()) {
        if !data.iter().any(|r| r.0 == p.id && r.1 == p.version) {
            continue;
        }
        if p.billing && p.pages.iter().any(manifest::Page::billing) {
            presentation.provider = Some(p);
        }
        let mut pages = vec![];
        for page in &p.pages {
            let mut value = json!(page);
            let row = data
                .iter()
                .find(|r| r.0 == p.id && r.2.as_deref() == Some(&page.id));
            value["revision"] = json!(row.and_then(|r| r.3).unwrap_or(0));
            if let Some(v) = row.and_then(|r| r.4.as_ref()).filter(|v| page.accepts(v)) {
                value["values"] = v.clone()
            }
            pages.push(value);
        }
        presentation
            .items
            .push(json!({"id":p.id,"name":p.name,"version":p.version,"pages":pages}));
    }
    Ok(presentation)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    version: String,
    revision: i64,
    values: Value,
}
async fn save(
    State(state): State<AppState>,
    user: User,
    Path((id, page)): Path<(String, String)>,
    Json(save): Json<Save>,
) -> ApiResult<Json<Value>> {
    if !user.can_sync_metadata() {
        return Err(DENIED);
    }
    let plugin = all().iter().find(|p| p.id == id).ok_or(MISSING)?;
    let form = plugin.pages.iter().find(|p| p.id == page).ok_or(MISSING)?;
    if plugin.version != save.version {
        return Err(STALE);
    }
    if !form.accepts(&save.values) || save.revision < 0 {
        return Err(INVALID);
    }
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("SELECT id FROM pwq_plugins.installed WHERE id=$1 AND version=$2 AND enabled AND NOT paused FOR SHARE")
        .bind(&id).bind(&save.version).fetch_one(&mut *tx).await?;
    let result=sqlx::query("INSERT INTO pwq_plugins.preferences AS x(account,plugin,page,version,revision,settings)
       SELECT $1,$2,$3,$4,1,$5 WHERE $6::bigint=0 OR EXISTS(SELECT FROM pwq_plugins.preferences WHERE account=$1 AND plugin=$2 AND page=$3 AND version=$4)
       ON CONFLICT(account,plugin,page,version) DO UPDATE SET revision=$6+1,settings=excluded.settings
       WHERE x.revision=$6")
        .bind(user.id).bind(&id).bind(&page).bind(save.version).bind(save.values).bind(save.revision).execute(&mut *tx).await?;
    if result.rows_affected() != 1 {
        return Err(STALE);
    }
    tx.commit().await?;
    Ok(Json(json!({"saved":true})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transform {
    input: String,
    version: String,
}
async fn transform(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<String>,
    Json(t): Json<Transform>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    if t.input.len() > 65536 {
        return Err(INVALID);
    }
    let p = all()
        .iter()
        .find(|p| p.id == id && p.transform)
        .ok_or(MISSING)?;
    if p.version != t.version {
        return Err(STALE);
    }
    p.active(&state.pool).await?;
    let permit = WORK.try_acquire().map_err(|_| UNAVAILABLE)?;
    let output = if let Some(module) = &p.wasm {
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            guest::invoke(module, t.input.into_bytes())
        })
        .await
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| UNAVAILABLE)?
    } else {
        let value = p
            .remote
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .request("transform", Some(&json!({"input":t.input})))
            .await?;
        value["output"]
            .as_str()
            .filter(|v| v.len() <= 65536)
            .ok_or(UNAVAILABLE)?
            .to_owned()
    };
    Ok(Json(json!({"output":output})))
}
async fn direct_billing(state: &AppState, user: &User) -> ApiResult<&'static Plugin> {
    user.account()?;
    let p = all().iter().find(|p| p.billing).ok_or(MISSING)?;
    // Match the existing direct-login billing boundary, including QR sessions.
    if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM devices WHERE id=$1 AND user_id=$2 AND is_login AND approved_by IS NULL AND NOT browser_qr AND expires>clock_timestamp())")
        .bind(user.device).bind(user.id).fetch_one(&state.pool).await?{return Err(DENIED)}
    p.active(&state.pool).await?;
    Ok(p)
}

async fn summary(State(state): State<AppState>, user: User) -> ApiResult<Response> {
    direct_billing(&state, &user).await?;
    entitlements::summary(state, user).await
}

async fn payment(state: AppState, user: User, path: &str, host: &str) -> ApiResult<Response> {
    let p = direct_billing(&state, &user).await?;
    let result = p
        .remote
        .as_ref()
        .ok_or(UNAVAILABLE)?
        .request(path, Some(&json!({"account":user.id})))
        .await?;
    let url = result["url"]
        .as_str()
        .and_then(|v| url::Url::parse(v).ok())
        .filter(|u| {
            u.scheme() == "https"
                && u.host_str() == Some(host)
                && u.port().is_none()
                && u.username().is_empty()
                && u.password().is_none()
        })
        .ok_or(UNAVAILABLE)?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"url":url.as_str()})),
    )
        .into_response())
}
async fn checkout(
    State(state): State<AppState>,
    user: User,
    Path(offer): Path<String>,
) -> ApiResult<Response> {
    if offer.len() > 96
        || !offer
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(INVALID);
    }
    payment(
        state,
        user,
        &format!("checkout/{offer}"),
        "checkout.stripe.com",
    )
    .await
}
async fn portal(State(state): State<AppState>, user: User) -> ApiResult<Response> {
    payment(state, user, "portal", "billing.stripe.com").await
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/plugins/{plugin}/pages/{page}", post(save))
        .route("/plugins/{plugin}/transform", post(transform))
        .route("/plugins/{plugin}/relay-grants", post(relay_grants::verify))
}
pub(super) fn payments() -> Router<AppState> {
    Router::new()
        .route("/cloud/account", get(summary))
        .route("/cloud/checkout/{offer}", post(checkout))
        .route("/cloud/portal", post(portal))
        .merge(gateway::routes())
        .merge(backups::routes())
}
