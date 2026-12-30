//! Typed evidence pins for opt-in model suggestions. Titles and excerpts are
//! read on demand with current grants and never form part of an exported draft.
use super::*;

#[derive(Deserialize, serde::Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Citation {
    Document { id: Uuid, version: i64 },
    Dialogue { id: Uuid, version: i64, line: Uuid },
}

const CHANGED: ApiError = ApiError(
    StatusCode::CONFLICT,
    "A cited source changed or is no longer available. Review the original and prepare a fresh draft.",
);

async fn resolve(
    tx: &mut auth::Tx,
    w: Uuid,
    c: Uuid,
    issuer: Uuid,
    pins: &[Citation],
) -> ApiResult<Vec<Value>> {
    if pins.is_empty() {
        return Ok(Vec::new());
    }
    if pins.len() > 8 {
        return Err(INVALID);
    }
    let policy = auth::access::Policy::load(tx, w, c, issuer).await?;
    if !policy.copy {
        return Err(DENIED);
    }
    let mut rows = Vec::with_capacity(pins.len());
    for (i, pin) in pins.iter().enumerate() {
        if pins[..i].contains(pin) {
            return Err(INVALID);
        }
        let row = match pin {
            Citation::Document { id, version } if *version > 0 => {
                sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object(
                    'title',left(body->>'title',160),'excerpt',left(body->>'text',800),'version',version)
                    FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND version=$4
                    AND allow_clone AND (visibility IN ('campaign','gm') OR
                      (visibility='selected' AND $5=ANY(recipients))) FOR SHARE")
                    .bind(w).bind(c).bind(id).bind(version).bind(issuer).fetch_optional(&mut **tx).await?
            }
            Citation::Dialogue { id, version, line } if *version > 0 => {
                if !policy.can_cite(*id) {
                    return Err(DENIED);
                }
                sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object(
                    'title',left(s.summary->>'name',160),'excerpt',left(l->>'text',1000),
                    'speaker',left(l->>'speaker',120),'time',left(l->>'time',32),'version',s.version)
                    FROM sessions s CROSS JOIN LATERAL jsonb_array_elements(s.body->'lines') AS l
                    WHERE s.workspace_id=$1 AND s.campaign_id=$2 AND s.id=$3 AND s.version=$4
                    AND NOT s.deleted AND l->>'id'=$5 AND coalesce(l->>'source','')<>'Foundry'
                    AND coalesce(l->>'foundry','false')='false' FOR SHARE OF s")
                    .bind(w).bind(c).bind(id).bind(version).bind(line.to_string()).fetch_optional(&mut **tx).await?
            }
            _ => return Err(INVALID),
        };
        rows.push(row.ok_or(CHANGED)?);
    }
    Ok(rows)
}

pub(crate) async fn attach(
    tx: &mut auth::Tx,
    w: Uuid,
    c: Uuid,
    issuer: Uuid,
    draft: Uuid,
    pins: Value,
) -> ApiResult<()> {
    let pins: Vec<Citation> = serde_json::from_value(pins).map_err(|_| INVALID)?;
    resolve(tx, w, c, issuer, &pins).await?;
    sqlx::query(
        "UPDATE wizard_drafts SET citations=$4 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3",
    )
    .bind(w)
    .bind(c)
    .bind(draft)
    .bind(sqlx::types::Json(pins))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn recheck(
    tx: &mut auth::Tx,
    w: Uuid,
    c: Uuid,
    issuer: Uuid,
    draft: Uuid,
) -> ApiResult<Vec<Value>> {
    let sqlx::types::Json(pins):sqlx::types::Json<Vec<Citation>>=sqlx::query_scalar(
        "SELECT citations FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 FOR SHARE")
        .bind(w).bind(c).bind(draft).fetch_one(&mut **tx).await?;
    resolve(tx, w, c, issuer, &pins).await
}

pub(super) async fn read(
    State(state): State<AppState>,
    user: User,
    Path((w, c)): Path<(Uuid, Uuid)>,
    Json(body): Json<Review>,
) -> ApiResult<Json<Value>> {
    let mut tx = authorise(&state.pool, &user, w, c).await?;
    if current(&mut tx, w, c).await?.1 != body.base {
        return Err(STALE);
    }
    let rows = recheck(&mut tx, w, c, user.id, body.id).await?;
    tx.commit().await?;
    Ok(Json(json!({"sources":rows})))
}
