//! Permission-filtered campaign replication. A checkpoint is a digest of the
//! visible version vector. A changed vector is compared with the caller's
//! previous keys, so removals never expose identifiers the caller didn't send.
use super::*;
mod atlas;
mod extras;
#[path = "../../quill_core/src/speaker_replica.rs"]
mod speaker_replica;
mod views;
use axum::{
    extract::{FromRequestParts, Path, Query},
    http::request::Parts,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/workspaces/{wid}/campaigns/{cid}/sync",
            get(index).post(delta),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/sync/{kind}",
            get(fetch).put(write),
        )
        .layer(DefaultBodyLimit::max(16 * 1024 * 1024))
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Cursor {
    cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Previous {
    account: Uuid,
    workspace: Uuid,
    campaign: Uuid,
    version: u8,
    known: BTreeMap<String, String>,
}
type Scope = (Uuid, Uuid);

async fn index(
    State(state): State<AppState>,
    user: User,
    Path(scope): Path<Scope>,
    Query(q): Query<Cursor>,
) -> ApiResult<Response> {
    manifest(state, user, scope, q.cursor, None).await
}
async fn delta(
    State(state): State<AppState>,
    user: User,
    Path(scope): Path<Scope>,
    Json(prev): Json<Previous>,
) -> ApiResult<Response> {
    if prev.version != 1
        || (prev.workspace, prev.campaign) != scope
        || prev.account != user.id
        || prev.known.len() > 100_000
        || prev
            .known
            .iter()
            .any(|(k, v)| k.len() > 160 || v.len() > 128)
    {
        return Err(INVALID);
    }
    manifest(state, user, scope, None, Some(prev.known)).await
}
fn private(data: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response()
}
async fn manifest(
    state: AppState,
    user: User,
    (w, c): Scope,
    cursor: Option<String>,
    previous: Option<BTreeMap<String, String>>,
) -> ApiResult<Response> {
    let mut tx = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    let member = user.lock_workspace(&mut tx, w).await?;
    let role = member.check(c, false)?;
    let policy = auth::access::Policy::load(&mut tx, w, c, user.id).await?;
    let (name,grant):(String,Option<Uuid>)=sqlx::query_as("SELECT c.name,a.revision FROM campaigns c LEFT JOIN campaign_access a
       ON (a.workspace_id,a.campaign_id,a.user_id)=(c.workspace_id,c.id,$3) WHERE c.workspace_id=$1 AND c.id=$2")
      .bind(w).bind(c).bind(user.id).fetch_one(&mut *tx).await?;
    if !policy.copy {
        return Err(DENIED);
    }
    let mut heads = BTreeMap::new();
    let revisions: Vec<(Uuid, i64, Option<Uuid>)> = sqlx::query_as(
        "SELECT s.id,s.version,h.stamp FROM sessions s LEFT JOIN replication_heads h ON
     (h.workspace_id,h.campaign_id,h.kind,h.id)=(s.workspace_id,s.campaign_id,'session',s.id)
     WHERE s.workspace_id=$1 AND s.campaign_id=$2 AND NOT deleted AND s.summary->>'live'='false'",
    )
    .bind(w)
    .bind(c)
    .fetch_all(&mut *tx)
    .await?;
    for (id, v, stamp) in revisions {
        if policy.can_cite(id) {
            heads.insert(
                format!("session/{id}"),
                format!("{v}:{}", stamp.unwrap_or_default()),
            );
        }
    }
    let audio:Vec<(Uuid,String,Uuid)>=sqlx::query_as("SELECT session_id,track,upload_id FROM audio_tracks WHERE workspace_id=$1 AND campaign_id=$2")
      .bind(w).bind(c).fetch_all(&mut *tx).await?;
    for (id, track, upload) in audio {
        if heads.contains_key(&format!("session/{id}")) && policy.track(&track).is_ok() {
            heads.insert(format!("recording/{id}/{track}"), upload.to_string());
        }
    }
    type DocumentHead = (Uuid, i64, bool, Option<Uuid>, Option<Uuid>);
    let documents: Vec<DocumentHead> = sqlx::query_as(
      "SELECT d.id,d.version,(d.body ? 'png' OR d.body ? 'image_data'),h.stamp,a.stamp FROM materials d
       LEFT JOIN replication_heads h ON (h.workspace_id,h.campaign_id,h.kind,h.id)=(d.workspace_id,d.campaign_id,'document',d.id)
       LEFT JOIN replication_heads a ON (a.workspace_id,a.campaign_id,a.kind,a.id)=(d.workspace_id,d.campaign_id,'discussion',d.id)
       WHERE d.workspace_id=$1 AND d.campaign_id=$2 AND d.allow_clone AND
       (d.author=$3 OR d.visibility='campaign' OR (d.visibility='gm' AND $4='owner') OR (d.visibility='selected' AND $3=ANY(d.recipients)))")
       .bind(w).bind(c).bind(user.id).bind(role).fetch_all(&mut *tx).await?;
    for (id, v, image, stamp, activity) in documents {
        let revision = format!("{v}:{}", stamp.unwrap_or_default());
        heads.insert(format!("document/{id}"), revision.clone());
        if image {
            heads.insert(format!("attachment/{id}"), revision);
        }
        heads.insert(
            format!("discussion/{id}"),
            activity.unwrap_or_default().to_string(),
        );
    }
    let metadata_allowed = user.can_sync_metadata();
    if metadata_allowed {
        let prefs: Vec<(String, i64)> = sqlx::query_as(
            "SELECT kind,version FROM campaign_preferences
          WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3 AND (kind<>'searches' OR $4)",
        )
        .bind(w)
        .bind(c)
        .bind(user.id)
        .bind(policy.transcript)
        .fetch_all(&mut *tx)
        .await?;
        for (kind, v) in prefs {
            heads.insert(kind, v.to_string());
        }
    }
    if member.owns(c) && metadata_allowed {
        let extras:Vec<(String,i64)>=sqlx::query_as("SELECT kind,version FROM campaign_resources WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3")
          .bind(w).bind(c).bind(user.id).fetch_all(&mut *tx).await?;
        for (kind, v) in extras {
            heads.insert(kind, v.to_string());
        }
    }
    tx.commit().await?;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    // A denied section should be tried again on an access change, not on each
    // transcript or document edit. Cover credential scope even for empty inventories.
    let rights = serde_json::to_vec(&(
        1,
        w,
        c,
        user.id,
        grant,
        role,
        metadata_allowed,
        policy.transcript,
    ))
    .map_err(|_| INVALID)?;
    let access = URL_SAFE_NO_PAD.encode(Sha256::digest(rights));
    let encoded = serde_json::to_vec(&(&access, &name, &heads)).map_err(|_| INVALID)?;
    let digest = URL_SAFE_NO_PAD.encode(Sha256::digest(encoded));
    let same = cursor.as_ref() == Some(&digest);
    let removed: Vec<_> = if let Some(known) = previous {
        let missing = known
            .keys()
            .filter(|key| !heads.contains_key(*key))
            .cloned()
            .collect();
        heads.retain(|key, rev| known.get(key) != Some(rev));
        missing
    } else {
        Vec::new()
    };
    if same {
        heads.clear();
    }
    Ok(private(
        json!({"version":1,"account":user.id,"workspace":w,"campaign":c,"name":name,"cursor":digest,
      "access":access,"metadata_allowed":metadata_allowed,"create_only":true,"unchanged":same,"resources":heads,"removed":removed}),
    ))
}

// A valid session-only token can still fetch an inventory for ordinary
// publication. Only interactive sign-ins may exchange private metadata.
struct MetadataUser(User);

impl FromRequestParts<AppState> for MetadataUser {
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Response> {
        let user = User::from_request_parts(parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        if !user.can_sync_metadata() {
            let mut denied = ApiError(
                StatusCode::FORBIDDEN,
                "Sign in again to sync campaign data.",
            )
            .into_response();
            denied.headers_mut().insert(
                "pwq-sync-denied",
                header::HeaderValue::from_static("credential"),
            );
            return Err(denied);
        }
        Ok(Self(user))
    }
}

type Resource = (Uuid, Uuid, String);
fn personal(kind: &str) -> bool {
    matches!(kind, "atlas" | "views" | "searches" | "vocabulary" | "pins")
}
async fn authorised_resource(
    state: &AppState,
    user: &User,
    (w, c, kind): &Resource,
) -> ApiResult<auth::Tx> {
    if !matches!(
        kind.as_str(),
        "roster"
            | "actors"
            | "chapters"
            | "references"
            | "foundry"
            | "identities"
            | "vocabulary"
            | "attribution"
            | "views"
            | "atlas"
            | "pins"
            | "searches"
    ) {
        return Err(INVALID);
    }
    let (mut tx, m) = user.workspace(&state.pool, *w).await?;
    m.check(*c, !personal(kind))?;
    let policy = auth::access::Policy::load(&mut tx, *w, *c, user.id).await?;
    if !policy.copy
        || (!personal(kind) && !m.owns(*c))
        || (kind == "searches" && !policy.transcript)
    {
        return Err(DENIED);
    }
    sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
        .bind(w)
        .bind(c)
        .fetch_one(&mut *tx)
        .await?;
    Ok(tx)
}
async fn fetch(
    State(state): State<AppState>,
    MetadataUser(user): MetadataUser,
    Path(scope): Path<Resource>,
) -> ApiResult<Response> {
    let mut tx = authorised_resource(&state, &user, &scope).await?;
    let (w, c, kind) = scope;
    let row: Option<(i64,Value)>=sqlx::query_as(if personal(&kind) {
        "SELECT version,body FROM campaign_preferences WHERE (workspace_id,campaign_id,author,kind)=($1,$2,$3,$4)"
    } else {"SELECT version,body FROM campaign_resources WHERE (workspace_id,campaign_id,author,kind)=($1,$2,$3,$4)"})
      .bind(w).bind(c).bind(user.id).bind(&kind).fetch_optional(&mut *tx).await?;
    // The first upload requires a fresh authorisation check and confirmation
    // that no previous private copy exists. An empty store has no payload.
    let (version, body) = match row {
        Some(row) => row,
        None if matches!(kind.as_str(), "identities" | "atlas") => (0, Value::Null),
        None => return Err(sqlx::Error::RowNotFound.into()),
    };
    Ok(private(
        json!({"version":version,"body":body,"kind":kind,"account":user.id,"workspace":w,"campaign":c}),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    account: Uuid,
    base: i64,
    operation: Uuid,
    body: Value,
}
async fn write(
    State(state): State<AppState>,
    MetadataUser(user): MetadataUser,
    Path(scope): Path<Resource>,
    Json(req): Json<Change>,
) -> ApiResult<Response> {
    let mut tx = authorised_resource(&state, &user, &scope).await?;
    let (w, c, kind) = scope;
    if req.account != user.id
        || req.base < 0
        || req.operation.is_nil()
        || !valid(&kind, &req.body, c)
    {
        return Err(INVALID);
    }
    if kind == "searches" {
        search::lock_searches(&mut tx, user.id).await?;
    }
    let result:Option<i64>=sqlx::query_scalar(if personal(&kind) {
      "INSERT INTO campaign_preferences AS d(workspace_id,campaign_id,author,kind,version,body,operation)
      SELECT $1,$2,$3,$4,1,$5,$6 WHERE $7::bigint=0 OR EXISTS(SELECT FROM campaign_preferences WHERE (workspace_id,campaign_id,author,kind)=($1,$2,$3,$4))
      ON CONFLICT(workspace_id,campaign_id,author,kind) DO UPDATE
      SET version=CASE WHEN d.operation=$6 THEN d.version ELSE d.version+1 END,body=$5,operation=$6
      WHERE (d.version=$7 AND d.operation<>$6) OR (d.operation=$6 AND d.body=$5 AND d.version-1=$7)
      RETURNING version"
    } else {"INSERT INTO campaign_resources AS d(workspace_id,campaign_id,author,kind,version,body,operation)
      SELECT $1,$2,$3,$4,1,$5,$6 WHERE $7::bigint=0 OR EXISTS(SELECT FROM campaign_resources WHERE (workspace_id,campaign_id,author,kind)=($1,$2,$3,$4))
      ON CONFLICT (workspace_id,campaign_id,author,kind) DO UPDATE
      SET version=CASE WHEN d.operation=$6 THEN d.version ELSE d.version+1 END,body=$5,operation=$6,changed_at=now()
      WHERE (d.version=$7 AND d.operation<>$6) OR (d.operation=$6 AND d.body=$5 AND d.version-1=$7)
      RETURNING version"})
      .bind(w).bind(c).bind(user.id).bind(&kind).bind(&req.body).bind(req.operation).bind(req.base)
      .fetch_optional(&mut *tx).await?;
    let version = result.ok_or(ApiError(
        StatusCode::CONFLICT,
        "Campaign data changed. Review both versions.",
    ))?;
    if kind == "searches" {
        // Keep browser-only syntax and row identities untouched.
        sqlx::query(
            "DELETE FROM saved_searches WHERE (workspace_id,campaign_id,user_id)=($1,$2,$3)
             AND pwq_common_search(query) AND NOT ($4::jsonb ? query)",
        )
        .bind(w)
        .bind(c)
        .bind(user.id)
        .bind(&req.body)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO saved_searches(workspace_id,campaign_id,user_id,query)
           SELECT $1,$2,$3,q FROM jsonb_object_keys($4::jsonb) q WHERE pwq_common_search(q) ON CONFLICT DO NOTHING")
           .bind(w).bind(c).bind(user.id).bind(&req.body).execute(&mut *tx).await?;
        if sqlx::query_scalar::<_, bool>(
            "SELECT count(*)>50 FROM saved_searches
             WHERE (workspace_id,campaign_id,user_id)=($1,$2,$3)",
        )
        .bind(w)
        .bind(c)
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?
        {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Remove a saved search first",
            ));
        }
    }
    if personal(&kind) {
        changes::account(&mut tx, user.id).await?;
    } else {
        changes::workspace(&mut tx, w).await?;
    }
    tx.commit().await?;
    Ok(private(json!({"version":version})))
}
fn valid(kind: &str, body: &Value, campaign: Uuid) -> bool {
    fn name(v: &Value) -> bool {
        v.as_str().is_some_and(|s| {
            !s.trim().is_empty() && s.len() <= 640 && !s.chars().any(char::is_control)
        })
    }
    fn id(s: &str) -> bool {
        Uuid::parse_str(s).is_ok_and(|u| !u.is_nil() && u.to_string() == s)
    }
    fn names(v: &Value) -> bool {
        v.as_array()
            .is_some_and(|rows| rows.len() <= 10000 && rows.iter().all(name))
    }
    fn keys(v: &Value, allowed: &[&str]) -> bool {
        v.as_object()
            .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
    }
    match kind {
        "pins" => {
            body.as_object().is_some_and(|o| o.len() == 1)
                && body["order"].as_array().is_some_and(|docs| {
                    let mut seen = std::collections::HashSet::new();
                    docs.len() <= 4096
                        && docs.iter().all(|v| {
                            keys(v, &["id", "active"])
                                && v["active"].is_boolean()
                                && v["id"].as_str().is_some_and(|s| id(s) && seen.insert(s))
                        })
                })
        }
        "atlas" => atlas::valid(body, campaign),
        "views" => views::valid(body),
        "searches" => body.as_object().is_some_and(|o| {
            o.len() <= 250
                && o.iter().all(|(q, v)| {
                    v == true
                        && !q.is_empty()
                        && q.trim() == q
                        && q.len() <= 512
                        && !q.chars().any(char::is_control)
                })
        }),
        "identities" => speaker_replica::valid(body),
        "vocabulary" | "attribution" => extras::valid(kind, body),
        "roster" => {
            keys(body, &["members", "gm", "defaults", "character_levels"])
                && names(&body["members"])
                && body.get("character_levels").is_none_or(|values| {
                    let members = body["members"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect::<std::collections::BTreeSet<_>>();
                    values.as_object().is_some_and(|levels| {
                        levels.len() <= members.len()
                            && levels.iter().all(|(member, level)| {
                                members.contains(member.as_str())
                                    && matches!(level.as_u64(), Some(1..=20))
                            })
                    })
                })
                && (body["gm"].is_null() || name(&body["gm"]))
                && body["defaults"].as_object().is_some_and(|o| {
                    o.iter()
                        .all(|(k, v)| !k.is_empty() && k.len() <= 640 && name(v))
                })
        }
        "actors" => {
            keys(body, &["actors", "groups", "stages"])
                && names(&body["actors"])
                && body["groups"].as_object().is_some_and(|o| {
                    o.iter().all(|(k, v)| {
                        !k.trim().is_empty()
                            && k.len() <= 640
                            && !k.chars().any(char::is_control)
                            && names(v)
                    })
                })
                && body["stages"]
                    .as_object()
                    .is_some_and(|o| o.iter().all(|(k, v)| id(k) && names(v)))
        }
        "chapters" => body.as_object().is_some_and(|o| {
            o.iter().all(|(k, v)| {
                id(k)
                    && v.as_array().is_some_and(|rows| {
                        rows.iter().all(|m| {
                            keys(m, &["id", "lineID", "title", "kind"])
                                && id(m["id"].as_str().unwrap_or_default())
                                && id(m["lineID"].as_str().unwrap_or_default())
                                && name(&m["title"])
                                && matches!(m["kind"].as_str(), Some("scene" | "chapter"))
                        })
                    })
            })
        }),
        "references" => body.as_object().is_some_and(|o| {
            o.iter().all(|(k, v)| {
                id(k)
                    && keys(v, &["title", "active", "sections"])
                    && name(&v["title"])
                    && v["active"].is_boolean()
                    && v["sections"].as_array().is_some_and(|rows| {
                        rows.iter().all(|s| {
                            keys(
                                s,
                                &["heading", "body", "page", "depth", "citation", "title"],
                            ) && s["heading"].is_string()
                                && s["body"].is_string()
                                && s["depth"].is_u64()
                                && s["title"].is_string()
                                && (s["page"].is_null() || s["page"].is_u64())
                                && (s["citation"].is_null() || s["citation"].is_string())
                        })
                    })
            })
        }),
        "foundry" => body.as_object().is_some_and(|o| {
            o.iter().all(|(k, v)| {
                id(k)
                    && keys(v, &["document", "revision"])
                    && name(&v["document"])
                    && name(&v["revision"])
            })
        }),
        _ => false,
    }
}
