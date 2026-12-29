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

    // Lock the reader before consulting either policy. Role and policy
    // changes acquire the workspace or affected membership exclusively.
    sqlx::query(
        "SELECT user_id FROM memberships
         WHERE workspace_id=$1 AND user_id=$2 AND (guest_until IS NULL OR guest_until>clock_timestamp()) AND (campaign_id IS NULL OR campaign_id=$3 OR EXISTS(
          SELECT FROM campaign_departures d WHERE (d.workspace_id,d.user_id,d.campaign_id)=($1,memberships.user_id,$3) AND d.rejoined_as IS NOT NULL))
         FOR SHARE",
    )
    .bind(wid)
    .bind(check.reader)
    .bind(cid)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(MISSING)?;

    // Extract only the stored identifiers. Never accept a session or line
    // from the caller and never expose the target's policy or other notes.
    let (sid, line, revision): (Uuid, Uuid, i64) = sqlx::query_as(
        "SELECT (body->>'session')::uuid, (body->>'line')::uuid, (body->>'source_version')::bigint
         FROM materials
         WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5
           AND (visibility='campaign' OR (visibility='selected' AND $6=ANY(recipients)))
           AND body ?& ARRAY['session','line','source_version']
           AND NOT EXISTS (SELECT FROM campaign_departures d
               WHERE (d.workspace_id,d.campaign_id,d.user_id)=($1,$2,$6) AND d.rejoined_as IS NULL)",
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
