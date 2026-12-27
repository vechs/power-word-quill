//! Keep the ordered evidence numbers separate from prose. All sources share
//! one revision, so a single policy decision covers the entire list.
use super::*;

pub(super) async fn prepare(
    tx: &mut auth::Tx,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    user: Uuid,
    item: &Material,
    body: &mut Value,
) -> ApiResult<()> {
    let Some(primary) = item.line else {
        if item.session.is_some() || item.source_version.is_some() || item.citation_lines.is_some()
        {
            return Err(INVALID);
        }
        return Ok(());
    };
    let sid = item.session.ok_or(INVALID)?;
    let policy = auth::access::Policy::load(tx, wid, cid, user).await?;
    policy.session(sid, false)?;
    if !(policy.transcript && policy.copy) {
        return Err(DENIED);
    }
    let mut expected = item.source_version;
    let ids = if let Some(ids) = &item.citation_lines {
        if item.kind != "knowledge"
            || expected.is_none()
            || ids.len() > 128
            || !ids.contains(&primary)
        {
            return Err(INVALID);
        }
        ids.iter().map(Uuid::to_string).collect::<Vec<_>>()
    } else if item.base > 0 && item.kind == "knowledge" {
        // Older editors send only the primary. Revalidate all previous sources
        // when it is unchanged. The final UPDATE checks this same material base.
        let previous: Option<(i64, Vec<String>)> = sqlx::query_as(
            "SELECT (body->>'source_version')::bigint,
                ARRAY(SELECT v->>'line' FROM jsonb_array_elements(body->'citations') AS v)
             FROM materials WHERE (workspace_id,campaign_id,id,author,version)=($1,$2,$3,$4,$5)
               AND body ? 'citations' AND body->>'session'=$6 AND body->>'line'=$7",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(user)
        .bind(item.base)
        .bind(sid.to_string())
        .bind(primary.to_string())
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((version, ids)) = previous {
            if expected.is_some_and(|v| v != version) {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "Source session changed. Reload the transcript.",
                ));
            }
            expected = Some(version);
            ids
        } else {
            vec![primary.to_string()]
        }
    } else {
        vec![primary.to_string()]
    };
    if ids.iter().collect::<std::collections::HashSet<_>>().len() != ids.len() {
        return Err(INVALID);
    }
    // One bounded result and one scan of the locked transcript. No line text
    // or notes are projected into the document.
    let rows:Vec<(String,Value,i64)>=sqlx::query_as(
        "SELECT l->>'id', l->'time', s.version FROM sessions s, jsonb_array_elements(body->'lines') l
          WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND NOT deleted AND l->>'id'=ANY($4) FOR SHARE OF s"
    ).bind(wid).bind(cid).bind(sid).bind(&ids).fetch_all(&mut **tx).await?;
    let mut ordered = Vec::with_capacity(ids.len());
    for line in ids {
        let (_, time, version) = rows
            .iter()
            .find(|(key, _, _)| *key == line)
            .ok_or(ApiError(
                StatusCode::CONFLICT,
                "Source line no longer available",
            ))?;
        if expected.is_some_and(|v| v != *version) {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Source session changed. Reload the transcript.",
            ));
        }
        if line == primary.to_string() {
            body["source_version"] = json!(version);
            body["session"] = json!(sid);
            body["line"] = json!(primary);
            body["time"] = time.clone();
        }
        ordered.push(json!({"line":line,"time":time}));
    }
    if ordered.len() > 1 || item.citation_lines.is_some() {
        body["citations"] = Value::Array(ordered)
    }
    Ok(())
}
