//! A saved citation is the only permitted source for a reader preview. Both
//! the author and the existing reader must still be able to copy that line.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    base: i64,
    reader: Uuid,
}

pub(super) async fn citation(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(check): Query<Check>,
) -> ApiResult<Json<Value>> {
    let (mut tx, membership) = user.workspace(&state.pool, wid).await?;
    if membership.check(cid, false)? == "viewer" || user.id == check.reader {
        return Err(MISSING);
    }

    // Use the same membership snapshot as a real reader. This includes
    // rejoined campaigns, departures, guest expiry and campaign deletion.
    // A role change or removal cannot commit until this transaction ends.
    auth::Membership::lock(&mut tx, wid, check.reader)
        .await?
        .check(cid, false)?;

    // Extract only the stored identifiers. Never accept a session or line
    // from the caller and never expose the target's policy or other notes.
    let (sid, line, revision): (Uuid, Uuid, i64) = sqlx::query_as(
        "SELECT (body->>'session')::uuid, (body->>'line')::uuid, (body->>'source_version')::bigint
         FROM materials
         WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5
           AND (visibility='campaign' OR (visibility='selected' AND $6=ANY(recipients)))
           AND body ?& ARRAY['session','line','source_version']",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .bind(check.base)
    .bind(check.reader)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;
    for who in [user.id, check.reader] {
        let policy = auth::access::Policy::load(&mut tx, wid, cid, who).await?;
        if !policy.can_cite(sid) {
            return Err(MISSING);
        }
    }
    // Lock in the normal session-before-material order. Recheck the note
    // version after taking the session lock to exclude a concurrent unshare.
    let excerpt: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('session',s.id,'version',s.version,'line',l->'id',
            'time',l->'time','text',left(l->>'text',500),'truncated',length(l->>'text')>500)
         FROM sessions s, jsonb_array_elements(body->'lines') l
         WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted
           AND s.version=$4 AND l->>'id'=$5 FOR SHARE OF s",
    )
    .bind(wid)
    .bind(cid)
    .bind(sid)
    .bind(revision)
    .bind(line.to_string())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;
    sqlx::query(
        "SELECT id FROM materials WHERE workspace_id=$1 AND campaign_id=$2
         AND id=$3 AND author=$4 AND version=$5 FOR SHARE",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .bind(check.base)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;
    Ok(Json(excerpt))
}
