//! Each Knowledge entry carries one session's ordered citations. Keep the first
//! cited session on the answer and link a private evidence card per other session.
//! All writes share the review transaction, including the final decision.
use super::*;

struct Group {
    session: Uuid,
    version: i64,
    lines: Vec<Uuid>,
}

fn group_sources(
    current: Uuid,
    anchors: &Value,
    origins: &Value,
    sources: &Value,
) -> ApiResult<Vec<Group>> {
    let mut groups: Vec<Group> = Vec::new();
    let lines = sources
        .as_array()
        .filter(|v| (1..=128).contains(&v.len()))
        .ok_or(INVALID)?;
    for line in lines {
        let key = line.as_str().ok_or(INVALID)?;
        let id = Uuid::parse_str(key).map_err(|_| INVALID)?;
        let session = match origins.get(key) {
            None => current,
            Some(v) => Uuid::parse_str(v.as_str().ok_or(INVALID)?).map_err(|_| INVALID)?,
        };
        if let Some(group) = groups.iter_mut().find(|g| g.session == session) {
            group.lines.push(id);
        } else {
            groups.push(Group {
                session,
                version: anchors[session.to_string()].as_i64().ok_or(INVALID)?,
                lines: vec![id],
            });
        }
    }
    Ok(groups)
}

pub(super) async fn save(
    tx: &mut Tx,
    user: &User,
    (w, c, current): Key,
    row: &sqlx::postgres::PgRow,
    mut answer: Value,
) -> ApiResult<Uuid> {
    let anchors: Value = row.try_get("anchors")?;
    let origins: Value = row.try_get("source_sessions")?;
    let groups = group_sources(current, &anchors, &origins, &answer["citation_lines"])?;
    let (first, extra) = groups.split_first().ok_or(INVALID)?;
    // Lock all context, even if the model cited only one of the input sessions.
    // Recheck the same job grant for every source and pin version through commit.
    let versions = anchors.as_object().ok_or(INVALID)?;
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id,version FROM sessions WHERE workspace_id=$1 AND campaign_id=$2
           AND id IN (SELECT key::uuid FROM jsonb_each($3::jsonb))
           AND NOT deleted AND pwq_job_access($1,$2,$4,id,NULL)
           ORDER BY id FOR SHARE",
    )
    .bind(w)
    .bind(c)
    .bind(&anchors)
    .bind(user.id)
    .fetch_all(&mut **tx)
    .await?;
    if rows.len() != versions.len()
        || rows
            .iter()
            .any(|(id, v)| anchors[id.to_string()].as_i64() != Some(*v))
    {
        return Err(changed());
    }
    let mut links = Vec::new();
    for (index, group) in extra.iter().enumerate() {
        let id = Uuid::new_v4();
        let card = json!({"base":0,"create_only":true,"kind":"knowledge","category":"Session",
            "visibility":"private","status":"unverified","title":format!("Evidence {}", index+2),
            "text":"See the cited transcript.","session":group.session,"source_version":group.version,
            "line":group.lines[0],"citation_lines":group.lines});
        crate::materials::save_review(tx, user, (w, c, id), card).await?;
        links.push(id);
    }
    if !links.is_empty() {
        answer["related"] = json!(links);
    }
    answer["session"] = json!(first.session);
    answer["source_version"] = json!(first.version);
    answer["line"] = json!(first.lines[0]);
    answer["citation_lines"] = json!(first.lines);
    let id = Uuid::new_v4();
    crate::materials::save_review(tx, user, (w, c, id), answer).await?;
    Ok(id)
}
