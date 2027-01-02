//! Check exact candidate matches for a private hosting service. No directory,
//! registration secrets, account metadata or partial matching are exposed.
use super::*;
use serde::Serialize;
use subtle::ConstantTimeEq;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Check {
    workspace: Uuid,
    campaign: Uuid,
    payer: Uuid,
    world: String,
    foundry_origin: String,
    shared: bool,
    revision: i64,
    relay_url: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    checks: Vec<Check>,
}

pub(super) async fn verify(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(input): Json<Input>,
) -> ApiResult<Response> {
    let provider = all()
        .iter()
        .find(|p| p.policy && p.id == id)
        .ok_or(MISSING)?;
    let secret = provider
        .remote
        .as_ref()
        .and_then(|s| s.verification.as_ref())
        .ok_or(MISSING)?;
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let token = values
        .next()
        .and_then(|v| v.as_bytes().strip_prefix(b"Bearer "))
        .ok_or(DENIED)?;
    if values.next().is_some() || !bool::from(secret.as_bytes().ct_eq(token)) {
        return Err(DENIED);
    }
    if input.checks.is_empty() || input.checks.len() > 100 {
        return Err(INVALID);
    }
    provider.active(&state.pool).await?;
    let active:Vec<bool>=sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM public.campaign_relays r
         JOIN public.campaign_owner_gms g ON (r.workspace_id,r.campaign_id,r.payer)=(g.workspace_id,g.campaign_id,g.user_id)
         WHERE (r.workspace_id,r.campaign_id,r.payer,r.world,r.foundry_origin,r.shared,r.revision,r.relay_url)=
           (q.workspace,q.campaign,q.payer,q.world,q.foundry_origin,q.shared,q.revision,q.relay_url)
           AND r.read_only_provider='' AND public.pwq_policy_allows(r.payer,'managed.relay')
           AND NOT EXISTS (SELECT FROM public.deleted_campaigns WHERE (workspace_id,campaign_id)=(r.workspace_id,r.campaign_id)))
         FROM ROWS FROM(jsonb_to_recordset($1) AS (workspace uuid,campaign uuid,payer uuid,world text,foundry_origin text,
             shared boolean,revision bigint,relay_url text)) WITH ORDINALITY AS q ORDER BY q.ordinality"
    ).bind(json!(input.checks)).fetch_all(&state.pool).await?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(json!({"active":active})),
    )
        .into_response())
}
