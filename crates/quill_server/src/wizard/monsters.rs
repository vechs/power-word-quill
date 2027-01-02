//! Author-owned PF2e collections and the encounter picker. Selecting a
//! creature snapshots only its name and effective level into a roster.
use super::*;
use auth::{Tx, access::Policy};
use templates::PAGE_SIZE;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    scope: String,
    #[serde(default)]
    q: String,
    #[serde(default)]
    page: usize,
    #[serde(default)]
    remaster: bool,
}

#[derive(Default)]
struct Sources {
    personal: bool,
    workspace: bool,
    campaign: bool,
    index: bool,
}

impl Sources {
    fn parse(s: &str) -> ApiResult<Self> {
        let mut sources = Self::default();
        let list = if s == "all" {
            "personal,workspace,campaign,index"
        } else {
            s
        };
        for key in list.split(',') {
            let enabled = match key {
                "personal" => &mut sources.personal,
                "workspace" => &mut sources.workspace,
                "campaign" => &mut sources.campaign,
                "index" => &mut sources.index,
                _ => return Err(INVALID),
            };
            if *enabled {
                return Err(INVALID);
            }
            *enabled = true;
        }
        Ok(sources)
    }
}

// The campaign lock holds the current membership for share. A campaign
// invitation (even several invitations) does not imply workspace access.
async fn library(tx: &mut Tx, w: Uuid, u: Uuid) -> ApiResult<(bool, bool)> {
    Ok(sqlx::query_as(
        "SELECT library_access, library_access AND role<>'viewer'
        FROM memberships WHERE workspace_id=$1 AND user_id=$2",
    )
    .bind(w)
    .bind(u)
    .fetch_one(&mut **tx)
    .await?)
}

pub(super) fn add_level(row: &mut Value, draft: &Value) -> ApiResult<()> {
    let level = draft["level"]
        .as_i64()
        .filter(|n| (-1..=25).contains(n))
        .ok_or(INVALID)?;
    let adjustment = draft["adjustment"].as_str().unwrap_or("normal");
    // v14 NPC.prepareBaseData treats the first two levels specially. Keep
    // out-of-budget results exact, so callers cannot silently rebalance them.
    let delta = match adjustment {
        "normal" => 0,
        "weak" if level == 1 => -2,
        "weak" => -1,
        "elite" if level < 1 => 2,
        "elite" => 1,
        _ => return Err(INVALID),
    };
    row["level"] = json!(level + delta);
    row["adjustment"] = json!(adjustment);
    Ok(())
}

pub(super) async fn list(
    State(state): State<AppState>,
    user: WizardUser,
    Path((w, c)): Path<(Uuid, Uuid)>,
    Query(filter): Query<Filter>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = design(&state.pool, &user, w, c).await?;
    if current(&mut tx, w, c).await?.0 != "pf2e" {
        return Err(STALE);
    }
    let policy = Policy::load(&mut tx, w, c, gm).await?;
    if !policy.copy {
        return Err(DENIED);
    }
    let mut sources = Sources::parse(&filter.scope)?;
    let (library_access, library_edit) = library(&mut tx, w, gm).await?;
    // Missing optional workspace access is an empty source. Keep a valid
    // native campaign lease (and unsaved local edits) intact.
    sources.workspace &= library_access;
    let viewer = Viewer {
        gm,
        edit: policy.edit,
        library_edit,
    };
    let response = search(&mut tx, w, c, &filter, &sources, Some(viewer)).await?;
    tx.commit().await?;
    Ok(Json(response))
}

struct Viewer {
    gm: Uuid,
    edit: bool,
    library_edit: bool,
}

// Search authorises and counts the exact same page snapshot. The outer
// query loads payloads only for the visible personal and workspace records.
// Neither campaign prose nor an author's identity is part of the roster.
async fn search(
    tx: &mut Tx,
    w: Uuid,
    c: Uuid,
    filter: &Filter,
    sources: &Sources,
    viewer: Option<Viewer>,
) -> ApiResult<Value> {
    if filter.page >= 2000
        || filter.q.chars().count() > 80
        || filter.q.chars().any(char::is_control)
    {
        return Err(INVALID);
    }
    let query = filter.q.trim();
    let offset = filter.page * PAGE_SIZE;
    let mut rows = Vec::new();
    let mut index_offset = offset;
    if sources.personal || sources.workspace || sources.campaign {
        let (total, page):(i64,Value)=sqlx::query_as(
            "WITH candidates AS (
                SELECT CASE WHEN workspace_id IS NULL THEN 1 ELSE 2 END AS tier,
                  id, collection, draft->>'name' AS name, draft->'level' AS level, draft->'adjustment' AS adjustment, game_sources
                FROM wizard_monsters WHERE
                  (($4 AND workspace_id IS NULL AND author=$3) OR
                   ($5 AND workspace_id=$1 AND (shared OR author=$3)))
                  AND (strpos(lower(draft->>'name'), lower($7))>0 OR strpos(lower(collection), lower($7))>0)
                UNION ALL
                SELECT 3,id,collection,draft->>'name',draft->'level',draft->'adjustment',game_sources
                FROM wizard_drafts WHERE $6 AND workspace_id=$1 AND campaign_id=$2 AND system='pf2e'
                  AND status='saved' AND draft->>'kind'='monster' AND ($3 IS NOT NULL OR (citations='[]' AND pwq_game_ai_allowed(game_sources)))
                  AND (strpos(lower(draft->>'name'), lower($7))>0 OR ($3 IS NOT NULL AND strpos(lower(collection), lower($7))>0))
            ), page AS (
                SELECT * FROM candidates ORDER BY tier,lower(name),id LIMIT $8 OFFSET $9
            )
            SELECT (SELECT count(*) FROM candidates),
                coalesce(jsonb_agg(jsonb_build_object('tier',p.tier,'name',p.name,'level',p.level,
                    'adjustment',p.adjustment,'game_sources',p.game_sources,'collection',CASE WHEN $3 IS NOT NULL THEN p.collection END)
                    || CASE WHEN p.tier=3 THEN '{}'::jsonb ELSE jsonb_build_object(
                        'id',m.id,'version',m.version,'shared',m.shared,'own',m.author=$3,'draft',m.draft) END
                    ORDER BY p.tier,lower(p.name),p.id),'[]'::jsonb)
            FROM page p LEFT JOIN wizard_monsters m ON p.tier<>3 AND m.id=p.id")
            .bind(w).bind(c).bind(viewer.as_ref().map(|v|v.gm))
            .bind(sources.personal).bind(sources.workspace).bind(sources.campaign)
            .bind(query).bind((PAGE_SIZE+1) as i64).bind(offset as i64).fetch_one(&mut **tx).await?;
        index_offset = offset.saturating_sub(total as usize);
        let Value::Array(items) = page else {
            return Err(INVALID);
        };
        for mut row in items {
            let tier = row["tier"].as_i64().ok_or(INVALID)?;
            let mut projected = json!({"name":row["name"],"scope":match tier {1=>"personal",2=>"workspace",_=>"campaign"}});
            add_level(&mut projected, &row)?;
            if row["game_sources"] != json!([]) {
                projected["game_sources"] = row["game_sources"].take();
            }
            if let Some(v) = &viewer {
                projected["collection"] = row["collection"].take();
                if tier != 3 {
                    validate_draft(&row["draft"])?;
                    projected["editable"] =
                        json!(row["own"] == true && v.edit && (tier == 1 || v.library_edit));
                    for key in ["id", "version", "shared", "draft"] {
                        projected[key] = row[key].take();
                    }
                }
            }
            rows.push(projected);
        }
    }
    if sources.index && rows.len() <= PAGE_SIZE {
        rows.extend(
            templates::roster(
                query,
                filter.remaster,
                index_offset,
                PAGE_SIZE + 1 - rows.len(),
                viewer.is_none(),
            )
            .await?,
        );
    }
    let more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    Ok(json!({"monsters":rows,"page":filter.page,"more":more}))
}

/// The MCP context grant covers just the current campaign. No personal
/// collection, workspace library, private collection path, citation-backed
/// document or archival data may enter the model's context.
pub(crate) async fn encounter_monsters(
    tx: &mut Tx,
    w: Uuid,
    c: Uuid,
    args: &Value,
) -> ApiResult<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        query: String,
        scope: String,
        #[serde(default)]
        page: usize,
        #[serde(default)]
        remaster: bool,
    }
    let request = Request::deserialize(args).map_err(|_| INVALID)?;
    let mut sources = Sources::default();
    match request.scope.as_str() {
        "all" => {
            sources.campaign = true;
            sources.index = true;
        }
        "campaign" => sources.campaign = true,
        "index" => sources.index = true,
        _ => return Err(INVALID),
    }
    let filter = Filter {
        scope: request.scope,
        q: request.query,
        page: request.page,
        remaster: request.remaster,
    };
    search(tx, w, c, &filter, &sources, None).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mutation {
    #[serde(default)]
    source_ids: Vec<String>,
    base: i64,
    #[serde(default)]
    strike_ranges: bool,
    #[serde(default)]
    wizard_rule_profiles: bool,
    #[serde(default)]
    wizard_template_origin: bool,
    scope: String,
    #[serde(default, deserialize_with = "provided")]
    id: Option<Uuid>,
    #[serde(default, deserialize_with = "provided")]
    version: Option<i64>,
    #[serde(default, deserialize_with = "provided")]
    shared: Option<bool>,
    #[serde(default, deserialize_with = "provided")]
    collection: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    draft: Option<Value>,
    #[serde(default)]
    delete: bool,
}

pub(super) async fn save(
    State(state): State<AppState>,
    user: WizardUser,
    Path((w, c)): Path<(Uuid, Uuid)>,
    Json(body): Json<Mutation>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = edit(&state.pool, &user, w, c).await?;
    copy::allow_export(&mut tx, w, c, gm).await?;
    let (system, revision) = current(&mut tx, w, c).await?;
    if system != "pf2e" || revision != body.base {
        return Err(STALE);
    }
    let workspace = match body.scope.as_str() {
        "personal" if body.shared != Some(true) => None,
        "workspace" => {
            if !library(&mut tx, w, gm).await?.1 {
                return Err(ApiError(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Workspace library editing is unavailable. Choose Personal or Campaign.",
                ));
            }
            Some(w)
        }
        _ => return Err(INVALID),
    };
    // Serialise creation limits across campaigns and server replicas.
    crate::collections::lock(&mut tx, gm).await?;
    let result = if body.delete {
        if body.shared.is_some() || body.collection.is_some() || body.draft.is_some() {
            return Err(INVALID);
        }
        sqlx::query(
            "DELETE FROM wizard_monsters WHERE id=$1 AND version=$2 AND author=$3
            AND workspace_id IS NOT DISTINCT FROM $4 RETURNING id",
        )
        .bind(body.id.ok_or(INVALID)?)
        .bind(body.version.ok_or(INVALID)?)
        .bind(gm)
        .bind(workspace)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(STALE)?;
        json!({})
    } else {
        upsert(&mut tx, &body, gm, workspace).await?
    };
    if let Some(id) = workspace {
        changes::workspace(&mut tx, id).await?;
    }
    changes::account(&mut tx, gm).await?;
    tx.commit().await?;
    Ok(Json(result))
}

async fn upsert(
    tx: &mut Tx,
    body: &Mutation,
    gm: Uuid,
    workspace: Option<Uuid>,
) -> ApiResult<Value> {
    let draft = body.draft.as_ref().ok_or(INVALID)?;
    let collection = body.collection.as_deref().ok_or(INVALID)?;
    if !library_path::valid(collection) || draft["kind"] != "monster" || draft["system"] != "pf2e" {
        return Err(INVALID);
    }
    validate_draft(draft)?;
    let (id, version, shared): (Uuid, i64, bool) = match (body.id, body.version) {
        (None, None) => {
            let full:bool=sqlx::query_scalar("SELECT EXISTS (SELECT FROM wizard_monsters WHERE author=$1 AND workspace_id IS NOT DISTINCT FROM $2 OFFSET 99)")
                .bind(gm).bind(workspace).fetch_one(&mut **tx).await?;
            if full {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "This collection scope is full. Remove a monster before adding another.",
                ));
            }
            sqlx::query_as(
                "INSERT INTO wizard_monsters(author,workspace_id,collection,draft,shared)
                VALUES($1,$2,$3,$4,$5) RETURNING id,version,shared",
            )
            .bind(gm)
            .bind(workspace)
            .bind(collection)
            .bind(draft)
            .bind(body.shared.unwrap_or(false))
            .fetch_one(&mut **tx)
            .await?
        }
        (Some(id), Some(version)) if version > 0 => {
            if !body.strike_ranges || !body.wizard_rule_profiles || !body.wizard_template_origin {
                let stored: Value = sqlx::query_scalar("SELECT draft FROM wizard_monsters
                    WHERE id=$1 AND version=$2 AND author=$3 AND workspace_id IS NOT DISTINCT FROM $4 FOR UPDATE")
                    .bind(id).bind(version).bind(gm).bind(workspace)
                    .fetch_optional(&mut **tx).await?.ok_or(STALE)?;
                require_legacy_safe_edit(
                    &stored,
                    body.strike_ranges,
                    body.wizard_rule_profiles,
                    body.wizard_template_origin,
                )?;
            }
            sqlx::query_as("UPDATE wizard_monsters SET collection=$1,draft=$2,shared=coalesce($3,shared),version=version+1
                WHERE id=$4 AND version=$5 AND author=$6 AND workspace_id IS NOT DISTINCT FROM $7
                RETURNING id,version,shared")
                .bind(collection).bind(draft).bind(body.shared).bind(id).bind(version).bind(gm).bind(workspace)
                .fetch_optional(&mut **tx).await?.ok_or(STALE)?
        }
        _ => return Err(INVALID),
    };
    let mut row = json!({"scope":body.scope,"id":id,"version":version,"editable":true,"shared":shared,
        "collection":collection,"draft":draft,"name":draft["name"]});
    let prior = sqlx::query_scalar("SELECT game_sources FROM wizard_monsters WHERE id=$1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    let merged = rights::merge(ruleset("pf2e")?.catalogue, prior, &body.source_ids).await?;
    if merged != json!([]) {
        rights::register(tx, &merged).await?;
        sqlx::query("UPDATE wizard_monsters SET game_sources=$2 WHERE id=$1")
            .bind(id)
            .bind(&merged)
            .execute(&mut **tx)
            .await?;
        row["game_sources"] = merged;
    }
    add_level(&mut row, draft)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_v14_levels() {
        for (level, weak, elite) in [(-1, -2, 1), (0, -1, 2), (1, -1, 2), (2, 1, 3), (25, 24, 26)] {
            for (adjustment, expected) in [("normal", level), ("weak", weak), ("elite", elite)] {
                let mut row = json!({});
                add_level(&mut row, &json!({"level":level,"adjustment":adjustment}))
                    .expect("level");
                assert_eq!(row["level"], expected);
            }
        }
    }
}
