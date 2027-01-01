//! Campaign transcript lookup. Queries stay out of URLs, and only an explicit
//! save persists search terms. Results always use current campaign grants.
use super::*;
use axum::{
    extract::Path,
    routing::{delete, post},
};
use serde::Deserialize;

type Scope = (Uuid, Uuid);

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/workspaces/{wid}/campaigns/{cid}/search", post(find))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/statistics",
            get(statistics),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/searches",
            get(list).post(save),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/searches/{id}",
            delete(remove),
        )
}

async fn authorised(pool: &PgPool, user: &User, (w, c): Scope) -> ApiResult<(auth::Tx, String)> {
    // View-only transcript readers are limited to interactive sessions.
    user.account()?;
    let (mut tx, membership) = user.workspace(pool, w).await?;
    let role = membership.check(c, false)?.to_owned();
    if !auth::access::Policy::load(&mut tx, w, c, user.id)
        .await?
        .transcript
    {
        return Err(DENIED);
    }
    sqlx::query("SELECT id FROM campaigns WHERE workspace_id=$1 AND id=$2")
        .bind(w)
        .bind(c)
        .fetch_one(&mut *tx)
        .await?;
    Ok((tx, role))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    query: String,
    after: Option<(Uuid, i64)>,
    #[serde(default)]
    documents: bool,
}

// Apply the same campaign and session visibility as dialogue search, before
// aggregating. No transcript bodies, session IDs or private annotations leave SQL.
async fn statistics(
    State(state): State<AppState>,
    user: User,
    Path((w, c)): Path<Scope>,
) -> ApiResult<Json<Value>> {
    let (mut tx, _) = authorised(&state.pool, &user, (w, c)).await?;
    sqlx::query("SELECT set_config('statement_timeout','4s',true)")
        .execute(&mut *tx)
        .await?;
    let summary: Value = sqlx::query_scalar(include_str!("statistics.sql"))
        .bind(w)
        .bind(c)
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
    Ok(Json(summary))
}

#[derive(Default)]
struct Filters<'a> {
    text: String,
    speaker: Option<&'a str>,
    actor: Option<&'a str>,
    tag: Option<&'a str>,
    session: Option<&'a str>,
    has: Option<&'a str>,
    colour: Option<i32>,
    source: Option<&'a str>,
    chapter: Option<&'a str>,
    scene: Option<&'a str>,
    flagged: bool,
    excluded: Vec<&'a str>,
}

// Structured filters are conjunctive. Preserve quotes in free text for
// PostgreSQL phrase matching. No user-controlled identifiers or SQL syntax.
fn parse(input: &str) -> ApiResult<Filters<'_>> {
    if input.trim().is_empty() || input.len() > 512 || input.contains('\0') {
        return Err(INVALID);
    }
    let mut f = Filters::default();
    let mut quoted = false;
    for part in input
        .split(|ch: char| {
            if ch == '"' {
                quoted = !quoted;
            }
            !quoted && ch.is_whitespace()
        })
        .filter(|s| !s.is_empty())
    {
        let filter = part.strip_prefix('-').unwrap_or(part);
        if let Some((key, v)) = filter
            .split_once(':')
            .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphabetic()))
        {
            let val = v.trim_matches('"');
            if val.is_empty() {
                return Err(INVALID);
            }
            if part.starts_with('-') {
                f.excluded.push(key);
            }
            match key {
                "source" if f.source.is_none() && matches!(val, "microphone" | "speaker") => {
                    f.source = Some(val)
                }
                "chapter" if f.chapter.is_none() => f.chapter = Some(val),
                "scene" if f.scene.is_none() => f.scene = Some(val),
                "is" if !f.flagged && val == "flagged" => f.flagged = true,
                "speaker" if f.speaker.is_none() => f.speaker = Some(val),
                "actor" if f.actor.is_none() => f.actor = Some(val),
                "session" if f.session.is_none() => f.session = Some(val),
                "tag"
                    if f.tag.is_none()
                        && matches!(
                            val,
                            "ic" | "ooc" | "narration" | "rules" | "table" | "unclassified"
                        ) =>
                {
                    f.tag = Some(val)
                }
                "has" if f.has.is_none() && matches!(val, "tag" | "actor" | "highlight") => {
                    f.has = Some(val)
                }
                "colour" if f.colour.is_none() => {
                    f.colour = Some(if val == "theme" {
                        0
                    } else {
                        val.parse::<i32>()
                            .ok()
                            .filter(|n| (1..=10).contains(n))
                            .ok_or(INVALID)?
                    })
                }
                _ => return Err(INVALID),
            }
        } else {
            if !f.text.is_empty() {
                f.text.push(' ');
            }
            f.text.push_str(part);
        }
    }
    if quoted {
        return Err(INVALID);
    }
    Ok(f)
}

async fn find(
    State(state): State<AppState>,
    user: User,
    Path((w, c)): Path<Scope>,
    Json(req): Json<Search>,
) -> ApiResult<Json<Value>> {
    let f = parse(&req.query)?;
    let (sid, pos) = req.after.unwrap_or((Uuid::nil(), 0));
    let (mut tx, role) = authorised(&state.pool, &user, (w, c)).await?;
    // Optional filters have very different selectivities. Keep the plan local
    // to this search, so a pooled connection cannot settle on a generic scan.
    sqlx::query("SELECT set_config('statement_timeout','4s',true),set_config('plan_cache_mode','force_custom_plan',true)")
        .execute(&mut *tx)
        .await?;
    // Document IDs are intersected with the client's live, authorised
    // snapshot. Never return snippets from the stored JSON.
    let mut result = json!({});
    if req.documents && !f.text.is_empty() && !req.query.contains(':') {
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM materials WHERE workspace_id=$1 AND campaign_id=$2
             AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='owner')
                  OR (visibility='selected' AND $3=ANY(recipients)))
             AND to_tsvector('simple',coalesce(body->>'title','') || ' ' ||
                 coalesce(body->>'text','') || ' ' || coalesce(body->>'tags',''))
                 @@ websearch_to_tsquery('simple',$5)
             ORDER BY changed_at DESC,id LIMIT 100",
        )
        .bind(w)
        .bind(c)
        .bind(user.id)
        .bind(role)
        .bind(&f.text)
        .fetch_all(&mut *tx)
        .await?;
        result["documents"] = json!(ids);
    }
    let mut rows: Vec<Value> = sqlx::query_scalar(include_str!("search.sql"))
        .bind(w)
        .bind(c)
        .bind(user.id)
        .bind(sid)
        .bind(pos)
        .bind(f.text)
        .bind(f.speaker)
        .bind(f.actor)
        .bind(f.session)
        .bind(f.tag)
        .bind(f.colour)
        .bind(f.has)
        .bind(f.source)
        .bind(f.chapter)
        .bind(f.scene)
        .bind(f.flagged)
        .bind(f.excluded)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    let more = rows.len() > 50;
    rows.truncate(50);
    result["rows"] = Value::Array(rows);
    result["more"] = json!(more);
    Ok(Json(result))
}

async fn list(
    State(state): State<AppState>,
    user: User,
    Path((w, c)): Path<Scope>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, _) = authorised(&state.pool, &user, (w, c)).await?;
    let rows = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',id,'query',query) FROM saved_searches
        WHERE (workspace_id,campaign_id,user_id)=($1,$2,$3) ORDER BY query LIMIT 50",
    )
    .bind(w)
    .bind(c)
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(rows))
}

pub(super) async fn lock_searches(tx: &mut auth::Tx, account: Uuid) -> ApiResult<()> {
    // Serialize the cap without taking a stronger lock on membership rows.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,34))")
        .bind(account.to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// Update only the shared subset, preserving expressions this server cannot execute.
async fn mirror(
    tx: &mut auth::Tx,
    w: Uuid,
    c: Uuid,
    account: Uuid,
    q: &str,
    add: bool,
) -> ApiResult<()> {
    sqlx::query("INSERT INTO campaign_preferences AS p(workspace_id,campaign_id,author,kind,version,operation,body)
       SELECT $1,$2,$3,'searches',1,gen_random_uuid(),CASE WHEN $5 THEN jsonb_build_object($4::text,true) ELSE '{}'::jsonb END WHERE pwq_common_search($4)
       ON CONFLICT (workspace_id,campaign_id,author,kind) DO UPDATE SET
       version=p.version+1,operation=excluded.operation,body=CASE WHEN $5 THEN p.body || excluded.body ELSE p.body - $4::text END
       WHERE (p.body ? $4::text)<>$5")
       .bind(w).bind(c).bind(account).bind(q).bind(add).execute(&mut **tx).await?;
    if add
        && sqlx::query_scalar::<_, bool>(
            "SELECT count(*)>250 FROM campaign_preferences p
        CROSS JOIN LATERAL jsonb_object_keys(p.body) WHERE
        (workspace_id,campaign_id,author,kind)=($1,$2,$3,'searches')",
        )
        .bind(w)
        .bind(c)
        .bind(account)
        .fetch_one(&mut **tx)
        .await?
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Remove a saved search first",
        ));
    }
    changes::account(tx, account).await?;
    Ok(())
}

async fn save(
    State(state): State<AppState>,
    user: User,
    Path((w, c)): Path<Scope>,
    Json(req): Json<Search>,
) -> ApiResult<Json<Value>> {
    parse(&req.query)?;
    let (mut tx, _) = authorised(&state.pool, &user, (w, c)).await?;
    lock_searches(&mut tx, user.id).await?;
    let id:Uuid=sqlx::query_scalar("INSERT INTO saved_searches(workspace_id,campaign_id,user_id,query)
        SELECT $1,$2,$3,$4 WHERE (SELECT count(*) FROM saved_searches
        WHERE (workspace_id,campaign_id,user_id)=($1,$2,$3))<50
        ON CONFLICT(workspace_id,campaign_id,user_id,query) DO UPDATE SET query=excluded.query RETURNING id")
        .bind(w).bind(c).bind(user.id).bind(req.query.trim()).fetch_optional(&mut *tx).await?
        .ok_or(ApiError(StatusCode::CONFLICT,"Remove a saved search first"))?;
    mirror(&mut tx, w, c, user.id, req.query.trim(), true).await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id})))
}

async fn remove(
    State(state): State<AppState>,
    user: User,
    Path((w, c, id)): Path<(Uuid, Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    let (mut tx, _) = authorised(&state.pool, &user, (w, c)).await?;
    lock_searches(&mut tx, user.id).await?;
    let removed:String=sqlx::query_scalar("DELETE FROM saved_searches WHERE (workspace_id,campaign_id,user_id,id)=($1,$2,$3,$4) RETURNING query")
        .bind(w).bind(c).bind(user.id).bind(id).fetch_one(&mut *tx).await?;
    mirror(&mut tx, w, c, user.id, &removed, false).await?;
    tx.commit().await?;
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn structured_filters_keep_quoted_terms() {
        let f = parse(r#"speaker:"River Stone" "the ship" colour:10 tag:ic"#).expect("filters");
        assert_eq!(f.speaker, Some("River Stone"));
        assert_eq!(f.text, "\"the ship\"");
        assert_eq!(f.colour, Some(10));
        let f=parse(r#"-speaker:"Adra Brook" source:speaker chapter:"The Pier" -scene:Flight -is:flagged -depart"#).expect("context");
        assert_eq!(f.chapter, Some("The Pier"));
        assert_eq!(f.excluded, ["speaker", "scene", "is"]);
        assert_eq!(f.text, "-depart");
        for query in [
            "",
            "source:discord",
            "-is:unknown",
            "-scene:",
            "chapter:x -chapter:y",
            "colour:11",
            "tag:unknown",
            "actor:",
            "actor:\"a",
            "tag:ic tag:ooc",
        ] {
            assert!(parse(query).is_err());
        }
    }
}
