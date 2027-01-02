//! GM-only campaign design. The server stores reviewed data, never Foundry
//! connection credentials, and has no write connection to a virtual tabletop.
use super::*;
use auth::WizardUser;
use axum::{
    extract::{Path, Query},
    routing::{delete, post},
};
use serde::Deserialize;
use std::sync::OnceLock;

pub(super) mod artwork;
mod catalogue;
pub(crate) mod citations;
mod copy;
mod dnd5e;
#[path = "../../quill_design/src/library_path.rs"]
mod library_path;
pub(crate) mod monsters;
pub(crate) mod pf2e;
pub(crate) mod rights;
pub(crate) mod templates;

struct Ruleset {
    id: &'static str,
    name: &'static str,
    validate: fn(&Value) -> ApiResult<Value>,
    // Each system opts in separately. No default publication rights.
    catalogue: Option<rights::Catalogue>,
}

const SYSTEMS: &[Ruleset] = &[
    Ruleset {
        id: "pf2e",
        name: "Pathfinder Second Edition",
        validate: pf2e::validate,
        catalogue: Some(templates::read_index),
    },
    Ruleset {
        id: "dnd5e",
        name: "Dungeons & Dragons Fifth Edition",
        validate: dnd5e::validate,
        catalogue: None,
    },
];

const STALE: ApiError = ApiError(
    StatusCode::CONFLICT,
    "The campaign library changed. Refresh and review the latest version.",
);
pub(super) static REQUIRE_PLAN: OnceLock<bool> = OnceLock::new();

pub(super) fn configure() -> Result<(), &'static str> {
    let enabled = match env::var("PWQ_WIZARD_REQUIRE_PLAN").as_deref() {
        Err(env::VarError::NotPresent) | Ok("0" | "false") => false,
        Ok("1" | "true") => true,
        _ => return Err("Set PWQ_WIZARD_REQUIRE_PLAN to true or false"),
    };
    REQUIRE_PLAN
        .set(enabled)
        .map_err(|_| "Wizard already configured")
}

pub(super) fn routes() -> Router<AppState> {
    const ROOT: &str = "/workspaces/{wid}/campaigns/{cid}/wizard";
    Router::new()
        .route(ROOT, get(read).put(select).post(save))
        .route(&format!("{ROOT}/destinations"), get(copy::destinations))
        .route(&format!("{ROOT}/copy"), post(copy::transfer))
        .route(&format!("{ROOT}/{{id}}"), delete(remove))
        .route(&format!("{ROOT}/catalogue"), post(catalogue::grant))
        .route(&format!("{ROOT}/review"), post(review))
        .route(&format!("{ROOT}/artwork"), post(artwork::remove))
        .route(
            &format!("{ROOT}/{{id}}/artwork"),
            get(artwork::preview).put(artwork::upload),
        )
        .route("/wizard/artwork/{code}", get(artwork::transfer))
        .route(&format!("{ROOT}/sources"), post(citations::read))
        .route(
            &format!("{ROOT}/monsters"),
            get(monsters::list).post(monsters::save),
        )
        .route(&format!("{ROOT}/choices"), get(templates::choices))
        .route(&format!("{ROOT}/templates"), get(templates::list))
}

/// Lock membership, the campaign and any required plan in the caller's transaction.
/// Only the current owner can act as GM.
pub(crate) async fn authorise(
    pool: &PgPool,
    user: &User,
    wid: Uuid,
    cid: Uuid,
) -> ApiResult<auth::Tx> {
    user.account()?;
    let mut tx = pool.begin().await?;
    lock_campaign(&mut tx, user, wid, cid).await?;
    Ok(tx)
}

async fn design(
    pool: &PgPool,
    user: &WizardUser,
    wid: Uuid,
    cid: Uuid,
) -> ApiResult<(auth::Tx, Uuid)> {
    let (mut tx, actor) = user.begin(pool).await?;
    lock_campaign(&mut tx, &actor, wid, cid).await?;
    Ok((tx, actor.id))
}

pub(crate) async fn edit(
    pool: &PgPool,
    user: &WizardUser,
    wid: Uuid,
    cid: Uuid,
) -> ApiResult<(auth::Tx, Uuid)> {
    let (mut tx, actor) = user.begin(pool).await?;
    lock_campaign(&mut tx, &actor, wid, cid).await?;
    if !auth::access::Policy::load(&mut tx, wid, cid, actor.id)
        .await?
        .edit
    {
        return Err(DENIED);
    }
    Ok((tx, actor.id))
}

async fn lock_campaign(tx: &mut auth::Tx, user: &User, wid: Uuid, cid: Uuid) -> ApiResult<()> {
    let m = user.lock_workspace(tx, wid).await?;
    if m.check(cid, false)? != "owner" {
        return Err(DENIED);
    }
    sqlx::query("SELECT id FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR NO KEY UPDATE")
        .bind(wid)
        .bind(cid)
        .fetch_one(&mut **tx)
        .await?;
    let enabled: bool = sqlx::query_scalar(
        "SELECT public.pwq_wizard_allowed(coalesce(
            (SELECT user_id FROM campaign_owners WHERE workspace_id=$1 AND campaign_id=$2),
            (SELECT user_id FROM memberships WHERE workspace_id=$1 AND role='owner')), $3)",
    )
    .bind(wid)
    .bind(cid)
    .bind(!crate::entitlements::policy() && REQUIRE_PLAN.get() != Some(&false))
    .fetch_one(&mut **tx)
    .await?;
    if !enabled {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "The campaign owner's plan does not include the wizard.",
        ));
    }
    Ok(())
}

fn ruleset(system: &str) -> ApiResult<&'static Ruleset> {
    SYSTEMS.iter().find(|r| r.id == system).ok_or(INVALID)
}

/// Validate a proposal without trusting its declared kind, destination or XP.
/// The returned balance is always derived, never supplied by a client.
pub(crate) fn validate_draft(draft: &Value) -> ApiResult<Value> {
    let ruleset = ruleset(draft["system"].as_str().ok_or(INVALID)?)?;
    (ruleset.validate)(draft)
}

async fn current(tx: &mut auth::Tx, wid: Uuid, cid: Uuid) -> ApiResult<(String, i64)> {
    Ok(sqlx::query_as(
        "SELECT system,revision FROM campaign_wizards WHERE workspace_id=$1 AND campaign_id=$2",
    )
    .bind(wid)
    .bind(cid)
    .fetch_optional(&mut **tx)
    .await?
    .unwrap_or_default())
}

async fn snapshot((mut tx, gm): (auth::Tx, Uuid), wid: Uuid, cid: Uuid) -> ApiResult<Json<Value>> {
    let (provider, target) = relay::review_provider(&mut tx, wid, cid, gm).await?;
    let (system, revision) = current(&mut tx, wid, cid).await?;
    type DraftRow = (Uuid, Value, String, i32, bool, String, String, Value);
    let rows:Vec<DraftRow>=sqlx::query_as("SELECT id,draft,origin,jsonb_array_length(citations),detached_copy,status,collection,game_sources FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 ORDER BY id")
        .bind(wid).bind(cid).fetch_all(&mut *tx).await?;
    // No identities, names, account data or cross-campaign character IDs.
    // Keep untracked levels explicit so an incomplete party cannot silently
    // become a smaller party in the encounter calculator.
    let party_levels = sqlx::query_scalar::<_, Option<i32>>(
        "SELECT p.level FROM campaign_players p
         JOIN memberships m USING(workspace_id,user_id)
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id) = (p.workspace_id,p.campaign_id,p.user_id)
         WHERE p.workspace_id=$1 AND p.campaign_id=$2
           AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp())
           AND (d.rejoined_as IS NOT NULL OR
                (d.user_id IS NULL AND (m.campaign_id IS NULL OR m.campaign_id=$2)))
           AND COALESCE(d.rejoined_as,m.role) <> 'viewer'
         ORDER BY p.level NULLS LAST",
    )
    .bind(wid)
    .bind(cid)
    .fetch_all(&mut *tx)
    .await?;
    let (monster_limit, item_limit) = artwork::limits(&mut tx, wid, cid).await?;
    let artwork: std::collections::HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id,sha256 FROM wizard_artwork WHERE workspace_id=$1 AND campaign_id=$2",
    )
    .bind(wid)
    .bind(cid)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let mut drafts = Vec::with_capacity(rows.len());
    for (id, draft, origin, count, copied, status, collection, game_sources) in rows {
        let balance = validate_draft(&draft)?;
        let mut entry = json!({"id":id,"draft":draft,"origin":origin,"balance":balance,"status":status,"collection":collection});
        if game_sources != json!([]) {
            entry["game_sources"] = game_sources;
        }
        if let Some(hash) = artwork.get(&id) {
            entry["artwork_sha256"] = json!(hash);
        }
        if count > 0 {
            entry["citation_count"] = json!(count);
        }
        if copied {
            entry["detached_copy"] = json!(true);
        }
        drafts.push(entry);
    }
    let notices = rights::resolve(&mut tx, drafts.iter().map(|d| &d["game_sources"])).await?;
    let systems = SYSTEMS
        .iter()
        .map(|r| json!({"id":r.id,"name":r.name}))
        .collect::<Vec<_>>();
    tx.commit().await?;
    Ok(Json(
        json!({"game_notices":notices,"catalogue":catalogue::provider(wid,cid,&target),"party_levels":party_levels,"review_provider":provider,"review_target":target,"strike_ranges":true,"wizard_rule_profiles":true,"wizard_template_origin":true,"artwork":artwork::origin().is_some(),"monster_upload_bytes":monster_limit,"item_upload_bytes":item_limit,"system":system,"systems":systems,"revision":revision,"drafts":drafts}),
    ))
}

async fn read(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    snapshot(design(&state.pool, &user, wid, cid).await?, wid, cid).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    base: i64,
    system: String,
}

async fn select(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Selection>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = edit(&state.pool, &user, wid, cid).await?;
    ruleset(&body.system)?;
    let (system, revision) = current(&mut tx, wid, cid).await?;
    if body.base != revision {
        return Err(STALE);
    }
    if system != body.system && count(&mut tx, wid, cid).await? > 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Empty the campaign library before changing game system.",
        ));
    }
    sqlx::query("INSERT INTO campaign_wizards(workspace_id,campaign_id,system,revision) VALUES($1,$2,$3,1)
        ON CONFLICT(workspace_id,campaign_id) DO UPDATE SET system=$3,revision=campaign_wizards.revision+1")
        .bind(wid).bind(cid).bind(body.system).execute(&mut *tx).await?;
    snapshot((tx, gm), wid, cid).await
}

async fn count(tx: &mut auth::Tx, wid: Uuid, cid: Uuid) -> ApiResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2",
    )
    .bind(wid)
    .bind(cid)
    .fetch_one(&mut **tx)
    .await?)
}

async fn advance(
    tx: &mut auth::Tx,
    wid: Uuid,
    cid: Uuid,
    base: i64,
    system: Option<&str>,
) -> ApiResult<()> {
    let row=sqlx::query("UPDATE campaign_wizards SET revision=revision+1 WHERE workspace_id=$1 AND campaign_id=$2 AND revision=$3 AND ($4::text IS NULL OR system=$4) RETURNING revision")
        .bind(wid).bind(cid).bind(base).bind(system).fetch_optional(&mut **tx).await?;
    row.ok_or(STALE)?;
    Ok(())
}

pub(crate) struct Placement<'a> {
    pub(crate) origin: &'a str,
    pub(crate) status: &'a str,
    pub(crate) collection: &'a str,
}

/// Caller holds the campaign lock and must roll back on any error. This path
/// is shared with authenticated proposals. HTTP clients cannot set origin.
pub(crate) async fn insert_draft(
    tx: &mut auth::Tx,
    wid: Uuid,
    cid: Uuid,
    base: i64,
    draft: &Value,
    placement: Placement<'_>,
) -> ApiResult<Uuid> {
    if !library_path::valid(placement.collection) {
        return Err(INVALID);
    }
    validate_draft(draft)?;
    let system = draft["system"].as_str().ok_or(INVALID)?;
    advance(tx, wid, cid, base, Some(system)).await?;
    if count(tx, wid, cid).await? >= 100 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "The campaign library is full. Remove an entry before adding another.",
        ));
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO wizard_drafts(workspace_id,campaign_id,id,system,draft,origin,status,collection) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(wid).bind(cid).bind(id).bind(system).bind(draft).bind(placement.origin).bind(placement.status).bind(placement.collection).execute(&mut **tx).await?;
    Ok(id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    #[serde(default)]
    source_ids: Vec<String>,
    base: i64,
    #[serde(default)]
    strike_ranges: bool,
    #[serde(default)]
    wizard_rule_profiles: bool,
    #[serde(default)]
    wizard_template_origin: bool,
    draft: Value,
    #[serde(default, deserialize_with = "provided")]
    status: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    collection: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    id: Option<Uuid>,
}

fn provided<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// Older clients rebuild drafts from the fields they recognise. Check
// the saved version under the same lock as the edit, even if kind changes.
fn require_legacy_safe_edit(
    stored: &Value,
    strike_ranges: bool,
    rule_profiles: bool,
    template_origin: bool,
) -> ApiResult<()> {
    if stored["system"] != "pf2e" {
        return Ok(());
    }
    if !template_origin && stored.get("template_origin").is_some() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This draft uses a Foundry template. Update PWQ or reload the browser before editing.",
        ));
    }
    if !rule_profiles && pf2e::uses_rule_profiles(stored) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This draft has newer Rule Elements. Update PWQ or reload the browser before editing.",
        ));
    }
    let ranged = |attack: &Value| {
        attack.get("range_increment").is_some() || attack.get("range_max").is_some()
    };
    if !strike_ranges
        && stored["kind"] == "monster"
        && (ranged(stored)
            || stored["attacks"]
                .as_array()
                .is_some_and(|list| list.iter().any(ranged)))
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This monster has ranged strikes. Update PWQ or reload the browser before editing.",
        ));
    }
    Ok(())
}

async fn save(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Edit>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = edit(&state.pool, &user, wid, cid).await?;
    if !matches!(body.status.as_deref(), None | Some("draft" | "saved"))
        || !body.collection.as_deref().is_none_or(library_path::valid)
    {
        return Err(INVALID);
    }
    let system = body.draft["system"].as_str().ok_or(INVALID)?;
    let sources = ruleset(system)?.catalogue;
    let id = if let Some(id) = body.id {
        validate_draft(&body.draft)?;
        advance(&mut tx, wid, cid, body.base, Some(system)).await?;
        if (!body.strike_ranges || !body.wizard_rule_profiles || !body.wizard_template_origin)
            && system == "pf2e"
        {
            let stored: Value = sqlx::query_scalar("SELECT draft FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 FOR UPDATE")
                .bind(wid).bind(cid).bind(id).fetch_one(&mut *tx).await?;
            require_legacy_safe_edit(
                &stored,
                body.strike_ranges,
                body.wizard_rule_profiles,
                body.wizard_template_origin,
            )?;
        }
        // Artwork belongs to one kind of object. Do not carry it through
        // a change of kind made by a client without artwork controls.
        sqlx::query(
            "DELETE FROM wizard_artwork a USING wizard_drafts d
            WHERE (a.workspace_id,a.campaign_id,a.id)=($1,$2,$3)
            AND (d.workspace_id,d.campaign_id,d.id)=(a.workspace_id,a.campaign_id,a.id)
            AND d.draft->>'kind'<>$4",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(body.draft["kind"].as_str().ok_or(INVALID)?)
        .execute(&mut *tx)
        .await?;
        // Editing an MCP proposal preserves its original attribution.
        sqlx::query("UPDATE wizard_drafts SET draft=$4,status=COALESCE($5,status),collection=COALESCE($6,collection) WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 RETURNING id")
            .bind(wid).bind(cid).bind(id).bind(&body.draft).bind(body.status).bind(body.collection).fetch_one(&mut *tx).await?;
        id
    } else {
        insert_draft(
            &mut tx,
            wid,
            cid,
            body.base,
            &body.draft,
            Placement {
                origin: "manual",
                status: body.status.as_deref().unwrap_or("draft"),
                collection: body.collection.as_deref().unwrap_or_default(),
            },
        )
        .await?
    };
    if !body.source_ids.is_empty() {
        let prior=sqlx::query_scalar("SELECT game_sources FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3").bind(wid).bind(cid).bind(id).fetch_one(&mut *tx).await?;
        let prior =
            catalogue::attach(&mut tx, (wid, cid, gm), system, prior, &body.source_ids).await?;
        let merged = rights::merge(sources, prior, &body.source_ids).await?;
        rights::register(&mut tx, &merged).await?;
        sqlx::query("UPDATE wizard_drafts SET game_sources=$4 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3").bind(wid).bind(cid).bind(id).bind(merged).execute(&mut *tx).await?;
    }
    snapshot((tx, gm), wid, cid).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    base: i64,
}

async fn remove(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(body): Query<Version>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = edit(&state.pool, &user, wid, cid).await?;
    advance(&mut tx, wid, cid, body.base, None).await?;
    sqlx::query(
        "DELETE FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 RETURNING id",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    snapshot((tx, gm), wid, cid).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    destination: Option<Value>,
    base: i64,
    id: Uuid,
}

async fn review(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Review>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorise(&state.pool, &user, wid, cid).await?;
    copy::allow_export(&mut tx, wid, cid, user.id).await?;
    let (system, revision) = current(&mut tx, wid, cid).await?;
    if body.base != revision {
        return Err(STALE);
    }
    if system != "pf2e" {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "This system supports PWQ drafts only.",
        ));
    }
    let (draft,sources):(Value,Value)=sqlx::query_as("SELECT draft,game_sources FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND system=$4")
        .bind(wid).bind(cid).bind(body.id).bind(system).fetch_one(&mut *tx).await?;
    let balance = validate_draft(&draft)?;
    citations::recheck(&mut tx, wid, cid, user.id, body.id).await?;
    let mut output = json!({"draft":draft,"balance":balance});
    exclude_archive(&mut output);
    if catalogue::restricted(&sources) {
        catalogue::destination(wid, cid, body.destination.as_ref().ok_or(DENIED)?, &sources)?;
    } else if sources != json!([]) {
        rights::export(&sources)?;
        let registry = rights::resolve(&mut tx, std::iter::once(&sources)).await?;
        if registry != json!({}) {
            output["draft"]["game_notices"] = registry;
        }
        output["draft"]["attribution"] = sources;
    }
    artwork::attach(&mut tx, (wid, cid), &body, &user, &mut output["draft"]).await?;
    let request = json!({"op":"wizard","draft":output["draft"]});
    let limit = if output["draft"].get("game_notices").is_some() {
        196608
    } else {
        32768
    };
    if request.to_string().len() > limit {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "This creation and its required notices exceed the Foundry export limit.",
        ));
    }
    let (world, relay_url, approval) = relay::wizard_target(
        &mut tx,
        wid,
        cid,
        user.id,
        body.destination.as_ref(),
        &output["draft"],
    )
    .await?;
    tx.commit().await?;
    output["world"] = json!(world);
    output["relay_url"] = json!(relay_url);
    if let Some(approval) = approval {
        output["approval"] = approval;
    }
    Ok(Json(output))
}

/// Only validated wizard responses are projected here. The GM can review the
/// exclusion count without exposing unsupported mechanical data externally.
pub(crate) fn exclude_archive(envelope: &mut Value) {
    if let Some(Value::Array(rows)) = envelope
        .get_mut("draft")
        .and_then(Value::as_object_mut)
        .and_then(|draft| draft.remove("preserved"))
    {
        envelope["preserved_count"] = json!(rows.len());
    }
}
