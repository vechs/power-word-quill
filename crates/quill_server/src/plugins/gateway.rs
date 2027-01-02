//! Scoped authorisation for the opt-in developer API and hosted document tools.
//! The provider supplies only policy. Keys and all reader-specific projections
//! stay with the data owner and share the workspace mutation barrier.
use super::*;
use axum::{extract::Query, http::HeaderMap, routing::delete};
use serde::Serialize;
use std::collections::BTreeMap;

mod mcp;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/cloud/grants", get(list).post(issue))
        .route("/cloud/grants/{grant}", delete(revoke))
        .route("/cloud/v1/{tool}", get(query))
        .route("/cloud/v1/{tool}/changes", post(changes))
        .route("/cloud/mcp", post(mcp::rpc))
        .layer(DefaultBodyLimit::max(1024 * 1024))
}

fn private(value: Value) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(value)).into_response()
}

async fn enabled(tx: &mut auth::Tx) -> ApiResult<()> {
    let p = all()
        .iter()
        .find(|p| p.policy && p.gateway)
        .ok_or(MISSING)?;
    sqlx::query("SELECT id FROM pwq_plugins.installed WHERE id=$1 AND version=$2 AND enabled AND NOT paused FOR SHARE")
        .bind(&p.id).bind(&p.version).fetch_one(&mut **tx).await?;
    Ok(())
}

async fn management(pool: &PgPool, user: User) -> ApiResult<auth::Tx> {
    // Match credential recovery's lock order. QR, paired and playback
    // credentials cannot issue, inspect or revoke external authorisations.
    let mut tx = pool.begin().await?;
    enabled(&mut tx).await?;
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR SHARE")
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(UNAUTH)?;
    sqlx::query(
        "SELECT id FROM devices WHERE id=$1 AND user_id=$2 AND expires>clock_timestamp()
        AND is_login AND approved_by IS NULL AND NOT browser_qr FOR SHARE",
    )
    .bind(user.device)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(UNAUTH)?;
    Ok(tx)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    workspace: Uuid,
    campaign: Uuid,
    audience: String,
    scopes: Vec<String>,
}
struct Subject {
    payer: Uuid,
    workspace: Uuid,
    campaign: Uuid,
}
struct Access {
    gm: bool,
    sessions: Option<Vec<Uuid>>,
    transcript: bool,
}

impl Subject {
    async fn authorise(&self, tx: &mut auth::Tx, audience: &str) -> ApiResult<Access> {
        let capability = match audience {
            "api" => "developer.api",
            "mcp" => "hosted.mcp",
            _ => return Err(INVALID),
        };
        let (gm, sessions, transcript) = sqlx::query_as(
            "SELECT g.user_id IS NOT NULL,a.sessions,coalesce(a.transcript,true)
             FROM memberships m JOIN campaigns c ON c.workspace_id=m.workspace_id AND c.id=$2
             LEFT JOIN campaign_owner_gms g ON (g.workspace_id,g.user_id,g.campaign_id)=(m.workspace_id,m.user_id,c.id)
             LEFT JOIN campaign_departures d ON (d.workspace_id,d.user_id,d.campaign_id)=(m.workspace_id,m.user_id,c.id)
             LEFT JOIN campaign_access a ON (a.workspace_id,a.user_id,a.campaign_id)=(m.workspace_id,m.user_id,c.id)
             WHERE m.guest_until IS NULL AND m.workspace_id=$1 AND m.user_id=$3 AND coalesce(a.copy,true)
             AND (m.campaign_id IS NULL OR m.campaign_id=c.id OR d.rejoined_as IS NOT NULL)
             AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
             AND NOT EXISTS(SELECT FROM deleted_campaigns WHERE workspace_id=m.workspace_id AND campaign_id=c.id)
             AND public.pwq_policy_allows($3,$4) FOR SHARE OF m,c")
            .bind(self.workspace).bind(self.campaign).bind(self.payer).bind(capability)
            .fetch_optional(&mut **tx).await?.ok_or(DENIED)?;
        Ok(Access {
            gm,
            sessions,
            transcript,
        })
    }
}

async fn issue(
    State(state): State<AppState>,
    user: User,
    Json(mut spec): Json<Grant>,
) -> ApiResult<Response> {
    if !(1..=3).contains(&spec.scopes.len())
        || spec.scopes.iter().any(|s| {
            !matches!(
                s.as_str(),
                "notes:read" | "knowledge:read" | "sessions:read"
            )
        })
    {
        return Err(INVALID);
    }
    spec.scopes.sort_unstable();
    spec.scopes.dedup();
    let payer = user.id;
    let mut tx = management(&state.pool, user).await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR SHARE")
        .bind(spec.workspace)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(DENIED)?;
    Subject {
        payer,
        workspace: spec.workspace,
        campaign: spec.campaign,
    }
    .authorise(&mut tx, &spec.audience)
    .await?;
    let token = format!("pwq_{}", auth::secret());
    let mut result: Value = sqlx::query_scalar(
        "INSERT INTO pwq_plugins.grants(digest,payer,workspace,campaign,scopes,audience)
         VALUES($1,$2,$3,$4,$5,$6) RETURNING jsonb_build_object('id',id,'expires',expires)",
    )
    .bind(auth::digest(&token))
    .bind(payer)
    .bind(spec.workspace)
    .bind(spec.campaign)
    .bind(spec.scopes)
    .bind(spec.audience)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    result["token"] = json!(token);
    Ok(private(result))
}

async fn list(State(state): State<AppState>, user: User) -> ApiResult<Response> {
    let payer = user.id;
    let mut tx = management(&state.pool, user).await?;
    let rows = sqlx::query_scalar::<_,Value>(
        "SELECT jsonb_build_object('id',id,'workspace',workspace,'campaign',campaign,'scopes',scopes,
         'audience',audience,'expires',expires) FROM pwq_plugins.grants WHERE payer=$1 AND expires>now() ORDER BY expires")
        .bind(payer).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(private(Value::Array(rows)))
}

async fn revoke(
    State(state): State<AppState>,
    user: User,
    Path(id): Path<Uuid>,
) -> ApiResult<Response> {
    let payer = user.id;
    let mut tx = management(&state.pool, user).await?;
    sqlx::query("DELETE FROM pwq_plugins.grants WHERE id=$1 AND payer=$2")
        .bind(id)
        .bind(payer)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(private(json!({})))
}

// A grant selects a single campaign. Never accept the payer or scope
// from an API caller, even on otherwise authenticated tool requests.
struct Reader {
    tx: auth::Tx,
    subject: Subject,
    access: Access,
    tools: Vec<String>,
}

impl Reader {
    async fn open(
        pool: &PgPool,
        headers: &HeaderMap,
        channel: &str,
        operation: &str,
    ) -> ApiResult<Self> {
        let mut authorizations = headers.get_all(header::AUTHORIZATION).iter();
        let token = authorizations
            .next()
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| v.starts_with("pwq_") && v.len() <= 93)
            .ok_or(UNAUTH)?;
        if authorizations.next().is_some() {
            return Err(UNAUTH);
        }
        let digest = auth::digest(token);
        let mut tx = pool.begin().await?;
        enabled(&mut tx).await?;
        sqlx::query(
            "SELECT w.id FROM workspaces w JOIN pwq_plugins.grants g ON g.workspace=w.id
            WHERE g.digest=$1 AND g.audience=$2 FOR SHARE OF w",
        )
        .bind(&digest)
        .bind(channel)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(UNAUTH)?;
        // Fresh snapshot after any concurrent change of owner or revocation.
        let (id, payer, workspace, campaign, scopes): (Uuid, Uuid, Uuid, Uuid, Vec<String>) =
            sqlx::query_as(
                "SELECT id,payer,workspace,campaign,scopes FROM pwq_plugins.grants
             WHERE digest=$1 AND audience=$2 AND expires>clock_timestamp() FOR SHARE",
            )
            .bind(digest)
            .bind(channel)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(UNAUTH)?;
        let subject = Subject {
            payer,
            workspace,
            campaign,
        };
        let access = subject.authorise(&mut tx, channel).await?;
        let mut tools: Vec<_> = scopes
            .iter()
            .filter_map(|s| s.strip_suffix(":read"))
            .filter(|s| *s != "sessions" || access.transcript)
            .map(str::to_owned)
            .collect();
        tools.sort_unstable();
        tools.dedup();
        if !(tools.iter().any(|s| s == operation)
            || channel == "mcp"
                && matches!(
                    operation,
                    "initialize" | "notifications/initialized" | "tools/list"
                ))
        {
            return Err(DENIED);
        }
        if !sqlx::query_scalar::<_, bool>("SELECT public.pwq_policy_gateway_call($1,$2,$3,$4)")
            .bind(payer)
            .bind(id)
            .bind(operation)
            .bind(channel)
            .fetch_one(&mut *tx)
            .await?
        {
            return Err(ApiError(
                StatusCode::TOO_MANY_REQUESTS,
                "Call allowance exhausted. Retry in a minute.",
            ));
        }
        Ok(Self {
            tx,
            subject,
            access,
            tools,
        })
    }

    async fn rows(
        &mut self,
        tool: &str,
        after: Option<Uuid>,
        stamps_only: bool,
    ) -> ApiResult<Vec<Entry>> {
        // Keep a single audience predicate for changes and reads. Never
        // retrieve the full material JSON, secret blocks, recipients or audio.
        let Subject {
            payer,
            workspace,
            campaign,
        } = self.subject;
        let limit = if stamps_only { 5001i64 } else { 50 };
        let rows: Vec<Record> = if tool == "sessions" {
            sqlx::query_as(
                "SELECT s.id,s.version,NULL::text,CASE WHEN NOT $5 THEN s.summary->>'name' END,NULL::text,h.stamp
                 FROM sessions s LEFT JOIN replication_heads h ON (h.workspace_id,h.campaign_id,h.kind,h.id)=
                   (s.workspace_id,s.campaign_id,'session',s.id)
                 WHERE s.workspace_id=$1 AND s.campaign_id=$2 AND NOT s.deleted AND s.id>$3
                   AND (NOT $5 OR s.summary->>'live'='false')
                   AND ($4::uuid[] IS NULL OR s.id=ANY($4)) ORDER BY s.id LIMIT $6")
            .bind(workspace).bind(campaign).bind(after.unwrap_or_default()).bind(&self.access.sessions)
            .bind(stamps_only).bind(limit).fetch_all(&mut *self.tx).await?
        } else {
            let kinds = if tool == "knowledge" {
                vec!["knowledge"]
            } else {
                vec!["note", "handout"]
            };
            sqlx::query_as(
                "SELECT m.id,m.version,m.kind,CASE WHEN NOT $7 THEN m.body->>'title' END,
                    CASE WHEN NOT $7 THEN left(m.body->>'text',4096) END,h.stamp
                 FROM materials m LEFT JOIN replication_heads h ON (h.workspace_id,h.campaign_id,h.kind,h.id)=
                    (m.workspace_id,m.campaign_id,'document',m.id)
                 WHERE m.workspace_id=$1 AND m.campaign_id=$2 AND m.id>$3 AND m.kind=ANY($4)
                    AND m.allow_clone AND (m.author=$5 OR m.visibility='campaign' OR (m.visibility='gm' AND $6)
                        OR (m.visibility='selected' AND $5=ANY(m.recipients))) ORDER BY m.id LIMIT $8")
            .bind(workspace).bind(campaign).bind(after.unwrap_or_default()).bind(kinds).bind(payer)
            .bind(self.access.gm).bind(stamps_only).bind(limit).fetch_all(&mut *self.tx).await?
        };
        if rows.len() > 5000 {
            return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "Too many changes"));
        }
        Ok(rows
            .into_iter()
            .map(|(id, version, kind, title, excerpt, stamp)| Entry {
                id,
                version,
                kind,
                title,
                excerpt,
                stamp,
            })
            .collect())
    }
}

type Record = (
    Uuid,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
);
#[derive(Serialize)]
struct Entry {
    id: Uuid,
    version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    excerpt: Option<String>,
    #[serde(skip)]
    stamp: Option<Uuid>,
}

#[derive(Deserialize)]
struct Cursor {
    after: Option<Uuid>,
}

async fn query(
    State(state): State<AppState>,
    Path(tool): Path<String>,
    Query(cursor): Query<Cursor>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let mut reader = Reader::open(&state.pool, &headers, "api", &tool).await?;
    let entries = reader.rows(&tool, cursor.after, false).await?;
    reader.tx.commit().await?;
    Ok(private(json!(entries)))
}

#[derive(Deserialize)]
struct Checkpoint {
    known: BTreeMap<Uuid, String>,
}

async fn changes(
    State(state): State<AppState>,
    Path(tool): Path<String>,
    headers: HeaderMap,
    Json(mut checkpoint): Json<Checkpoint>,
) -> ApiResult<Response> {
    if checkpoint.known.len() > 5000 {
        return Err(INVALID);
    }
    let mut reader = Reader::open(&state.pool, &headers, "api", &tool).await?;
    let mut changed = BTreeMap::new();
    for row in reader.rows(&tool, None, true).await? {
        let stamp = format!(
            "{}:{}",
            row.version,
            row.stamp
                .map_or_else(|| "initial".into(), |id| id.to_string())
        );
        if checkpoint.known.remove(&row.id).as_ref() != Some(&stamp) {
            changed.insert(row.id, stamp);
        }
    }
    reader.tx.commit().await?;
    Ok(private(
        json!({"workspace":reader.subject.workspace,"campaign":reader.subject.campaign,
        "changed":changed,"removed":checkpoint.known.into_keys().collect::<Vec<_>>()}),
    ))
}
