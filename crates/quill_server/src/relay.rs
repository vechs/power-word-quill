//! Campaign relay presets. The server never connects to user-provided URLs.
//! Managed provisioning goes only to the deployment's configured control plane.
use super::*;
use axum::extract::Path;
use serde::Deserialize;
use std::sync::OnceLock;

mod approval;
mod provision;
mod rolls;
use provision::Control;
static CONTROL: OnceLock<Control> = OnceLock::new();
static ORIGINS: OnceLock<Vec<String>> = OnceLock::new();

pub(super) fn configure() -> Result<(), &'static str> {
    let origins = parse_origins(&env::var("PWQ_RELAY_ORIGINS").unwrap_or_default())?;
    approval::configure(&origins)?;
    ORIGINS
        .set(origins)
        .map_err(|_| "Relay already configured")?;
    if let Some(service) = Control::configured()? {
        CONTROL
            .set(service)
            .map_err(|_| "Relay already configured")?;
    }
    Ok(())
}

pub(super) fn managed_configured() -> bool {
    CONTROL.get().is_some()
}

fn endpoint(raw: &str) -> bool {
    raw.len() <= 512
        && security::public_origin(raw).is_ok_and(|canonical| canonical == raw)
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":/.-[]".contains(&b))
}

fn parse_origins(raw: &str) -> Result<Vec<String>, &'static str> {
    const ERROR: &str = "Set PWQ_RELAY_ORIGINS to comma-separated HTTPS origins";
    let mut out = vec![];
    for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let origin = entry.trim_end_matches('/');
        let valid = if let Some(suffix) = origin.strip_prefix("https://*.") {
            suffix.contains('.')
                && suffix.split('.').all(|label| !label.is_empty())
                && suffix.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')
                })
                && endpoint(&format!("https://test.{suffix}"))
        } else {
            endpoint(origin)
        };
        if !valid || raw.len() > 2048 {
            return Err(ERROR);
        }
        out.push(origin.to_string());
    }
    Ok(out)
}

pub(super) fn connections() -> String {
    ORIGINS
        .get()
        .into_iter()
        .flatten()
        .map(|o| format!(" wss://{}", &o[8..]))
        .collect()
}

fn allowed(origins: &[String], url: &str) -> bool {
    endpoint(url)
        && origins.iter().any(|o| {
            o == url
                || o.strip_prefix("https://*.").is_some_and(|suffix| {
                    url[8..]
                        .strip_suffix(suffix)
                        .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1)
                })
        })
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/workspaces/{wid}/campaigns/{cid}/vtt",
            get(read).put(select_provider),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/foundry-relay",
            get(read).put(write),
        )
        .route(
            "/workspaces/{wid}/sessions/{cid}/{sid}/foundry-rolls",
            get(rolls::list)
                .post(rolls::record)
                .layer(DefaultBodyLimit::max(2048)),
        )
}

pub(super) async fn require_detached(
    tx: &mut auth::Tx,
    wid: Uuid,
    campaign: Option<Uuid>,
    payer: Uuid,
) -> ApiResult<()> {
    let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM campaign_relays WHERE workspace_id=$1 AND payer=$2 AND ($3::uuid IS NULL OR campaign_id=$3))")
        .bind(wid).bind(payer).bind(campaign).fetch_one(&mut **tx).await?;
    if active {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Disconnect the managed relay before deleting or transferring ownership.",
        ));
    }
    Ok(())
}

#[derive(Default, Deserialize)]
struct Preset {
    read_only_provider: String,
    revision: i64,
    world: String,
    relay_url: String,
    shared: bool,
    foundry_origin: String,
    payer: Option<Uuid>,
}
impl Preset {
    fn target(&self) -> Value {
        json!({"relay_url":self.relay_url,"world":self.world,"revision":self.revision})
    }
    fn visible(&self, owner: bool) -> bool {
        self.shared || owner
    }

    fn view(&self, owner: bool, login: bool) -> Value {
        let managed = self.payer.is_some();
        let editable = login && owner;
        let visible = self.visible(owner);
        let url = if visible { &self.relay_url } else { "" };
        let browser = ORIGINS.get().is_some_and(|origins| allowed(origins, url));
        json!({
            "provider": if visible && !self.read_only_provider.is_empty() {self.read_only_provider.as_str()} else if url.is_empty() { "none" } else { "foundry" },
            "configured": !url.is_empty(),
            "editable":editable,
            "managed_available":login && owner && CONTROL.get().is_some(),
            "managed":managed && visible,
            "browser":browser,
            "relay_url":url,
            "world":if visible {self.world.as_str()} else {""},
            "revision":if visible {self.revision} else {0},
            "shared":self.shared,
            "foundry_origin":if editable { self.foundry_origin.as_str() } else {""},
        })
    }
}

async fn preset(tx: &mut auth::Tx, wid: Uuid, cid: Uuid) -> ApiResult<Preset> {
    let value: Option<sqlx::types::Json<Preset>> = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM campaign_relays p WHERE workspace_id=$1 AND campaign_id=$2",
    )
    .bind(wid)
    .bind(cid)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(value.map(|v| v.0).unwrap_or_default())
}

/// This is a presentation hint only. Publication rechecks the destination.
pub(super) async fn review_provider(
    tx: &mut auth::Tx,
    wid: Uuid,
    cid: Uuid,
    gm: Uuid,
) -> ApiResult<(&'static str, Value)> {
    let destination = preset(tx, wid, cid).await?;
    Ok(if reviewable(&destination, gm) {
        let target = if approval::issuer(wid, cid, &destination).is_some() {
            destination.target()
        } else {
            Value::Null
        };
        ("foundry", target)
    } else {
        ("none", Value::Null)
    })
}

pub(super) fn fingerprint(value: &Value) -> String {
    approval::encode(
        ring::digest::digest(&ring::digest::SHA256, value.to_string().as_bytes()).as_ref(),
    )
}

pub(super) async fn catalogue_grant(
    tx: &mut auth::Tx,
    wid: Uuid,
    cid: Uuid,
    gm: Uuid,
    target: &Value,
    mut request: Value,
) -> ApiResult<Value> {
    let destination = preset(tx, wid, cid).await?;
    if !reviewable(&destination, gm) || &destination.target() != target {
        return Err(DENIED);
    }
    request["scope"] = json!(fingerprint(&json!([wid, cid, gm, target])));
    let wire = request.to_string();
    if wire.len() > 2048 {
        return Err(INVALID);
    }
    let mut grant = approval::issuer(wid, cid, &destination)
        .ok_or(DENIED)?
        .sign(wid, cid, &destination, wire, true)
        .await?;
    grant["relay_url"] = json!(destination.relay_url);
    Ok(grant)
}

fn reviewable(destination: &Preset, gm: Uuid) -> bool {
    destination.read_only_provider.is_empty()
        && (destination.shared || destination.payer.is_none_or(|payer| payer == gm))
        && !destination.world.is_empty()
        && ORIGINS
            .get()
            .is_some_and(|origins| allowed(origins, &destination.relay_url))
}

/// Only the campaign preset may determine the reviewed wizard destination.
/// The caller holds the campaign row lock across validation and this lookup.
pub(super) async fn wizard_target(
    tx: &mut auth::Tx,
    wid: Uuid,
    cid: Uuid,
    gm: Uuid,
    expected: Option<&Value>,
    draft: &Value,
) -> ApiResult<(String, String, Option<Value>)> {
    let destination = preset(tx, wid, cid).await?;
    if !reviewable(&destination, gm) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Configure an accessible browser-enabled campaign relay before reviewing a Foundry import.",
        ));
    }
    let approval = if let Some(expected) = expected {
        if expected != &destination.target() {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "The relay changed. Refresh and review the destination.",
            ));
        }
        Some(
            approval::issuer(wid, cid, &destination)
                .ok_or(DENIED)?
                .issue(wid, cid, &destination, draft)
                .await?,
        )
    } else {
        None
    };
    Ok((destination.world, destination.relay_url, approval))
}

async fn read(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    let owner = m.check(cid, false)? == "owner";
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    Ok(Json(
        preset(&mut tx, wid, cid)
            .await?
            .view(owner, user.account().is_ok()),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    base: i64,
    world: String,
    #[serde(default)]
    relay_url: String,
    #[serde(default)]
    foundry_origin: String,
    shared: bool,
}

// One binding per campaign. Keep the original Foundry route for older
// clients and a single revision, authorisation and provisioning transaction.
#[derive(Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase", deny_unknown_fields)]
enum Binding {
    None { base: i64 },
    Foundry(Change),
    Owlbear { base: i64 },
}

async fn select_provider(
    state: State<AppState>,
    user: User,
    path: Path<(Uuid, Uuid)>,
    Json(binding): Json<Binding>,
) -> ApiResult<Json<Value>> {
    let adapter = if matches!(binding, Binding::Owlbear { .. }) {
        "owlbear"
    } else {
        ""
    };
    let change = match binding {
        Binding::Foundry(change) if !change.world.is_empty() => change,
        Binding::Foundry(_) => return Err(INVALID),
        Binding::None { base } | Binding::Owlbear { base } => Change {
            base,
            world: String::new(),
            relay_url: String::new(),
            foundry_origin: String::new(),
            shared: false,
        },
    };
    save(state, user, path, Json(change), adapter).await
}

async fn write(
    state: State<AppState>,
    user: User,
    path: Path<(Uuid, Uuid)>,
    body: Json<Change>,
) -> ApiResult<Json<Value>> {
    save(state, user, path, body, "").await
}

async fn save(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Change>,
    adapter: &str,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    if m.check(cid, false)? != "owner" {
        return Err(DENIED);
    }
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR NO KEY UPDATE")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut *tx)
        .await?;
    let previous = preset(&mut tx, wid, cid).await?;
    // Replacing a live connection always takes a separate reviewed disconnect.
    if !adapter.is_empty() && !previous.relay_url.is_empty() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Remove the Foundry relay before switching tabletop.",
        ));
    }
    let managed = !body.foundry_origin.is_empty();
    if previous.payer.is_some_and(|id| id != user.id) {
        return Err(DENIED);
    }
    if previous.revision != body.base {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Relay settings changed. Reopen them to review the latest version.",
        ));
    }
    let clear = body.world.is_empty() && body.relay_url.is_empty() && !managed;
    if clear && body.shared
        || !clear
            && (!(1..=64).contains(&body.world.len())
                || !body
                    .world
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                || if managed {
                    !body.relay_url.is_empty() || !endpoint(&body.foundry_origin)
                } else {
                    !endpoint(&body.relay_url)
                })
    {
        return Err(INVALID);
    }
    if previous.payer.is_some() && !managed && !clear {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Disconnect the managed relay first.",
        ));
    }
    let mut result = Preset {
        read_only_provider: adapter.to_owned(),
        revision: body.base + 1,
        world: body.world,
        relay_url: body.relay_url,
        foundry_origin: body.foundry_origin,
        shared: body.shared,
        payer: managed.then_some(user.id),
    };
    let mut secret = None;
    if managed
        && entitlements::policy()
        && !sqlx::query_scalar::<_, bool>("SELECT public.pwq_policy_allows($1,'managed.relay')")
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?
    {
        return Err(DENIED);
    }
    if managed || previous.payer.is_some() {
        let service = CONTROL.get().ok_or(ApiError(
            StatusCode::CONFLICT,
            "Managed relay is unavailable.",
        ))?;
        secret = service.apply(wid, cid, user.id, &mut result).await?;
    }
    sqlx::query("INSERT INTO campaign_relays(workspace_id,campaign_id,revision,relay_url,world,shared,foundry_origin,payer,read_only_provider)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
        ON CONFLICT(workspace_id,campaign_id) DO UPDATE SET revision=$3,relay_url=$4,world=$5,shared=$6,foundry_origin=$7,payer=$8,read_only_provider=$9")
        .bind(wid).bind(cid).bind(result.revision).bind(&result.relay_url).bind(&result.world).bind(result.shared)
        .bind(&result.foundry_origin).bind(result.payer).bind(adapter).execute(&mut *tx).await?;
    auth::admin::audit(
        &mut tx,
        wid,
        user.id,
        if adapter.is_empty() && previous.read_only_provider.is_empty() {
            "Changed Foundry relay"
        } else {
            "Changed campaign tabletop"
        },
        None,
        None,
        None,
    )
    .await?;
    changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    let mut response = result.view(true, true);
    if let Some(secret) = secret {
        response["gm_secret"] = Value::String(secret);
    }
    Ok(Json(response))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relay_origins_are_explicit_and_cannot_widen_the_csp() {
        let list = parse_origins("https://relay.example.org:8443, https://*.relay.example.org")
            .expect("valid list");
        for ok in [
            "https://relay.example.org:8443",
            "https://game.relay.example.org",
        ] {
            assert!(allowed(&list, ok));
        }
        for bad in [
            "https://relay.example.org",
            "https://evilrelay.example.org",
            "https://game.relay.example.org:8443",
        ] {
            assert!(!allowed(&list, bad));
        }
        for bad in [
            "https://*.com",
            "https://*",
            "https://x@relay.example.org",
            "https://relay.example.org/a",
            "https://relay.example.org; script-src 'none'",
            "http://relay.example.org",
        ] {
            assert!(parse_origins(bad).is_err());
        }
    }
}
