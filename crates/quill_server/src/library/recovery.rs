//! A portable, read-only inventory for a new desktop. Each request authorises
//! independently. The client compares the entire version vector before install.
use super::*;

pub(super) async fn snapshot(
    state: &AppState,
    user: &User,
    wid: Uuid,
) -> ApiResult<(auth::Tx, auth::Membership)> {
    // Keep names, permissions, attachments and content revisions on the same
    // PostgreSQL snapshot. Never hold a transaction across page requests.
    let mut tx = state.pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    let membership = user.lock_workspace(&mut tx, wid).await?;
    Ok((tx, membership))
}

pub(super) async fn manifest(
    tx: &mut auth::Tx,
    wid: Uuid,
    user: Uuid,
    m: &auth::Membership,
) -> ApiResult<Value> {
    // A workspace may have hundreds of campaigns with no sessions. List
    // identities in one query and apply the effective GM role per campaign.
    let campaigns: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id', c.id, 'name', c.name, 'grant', p.revision,
            'documents', COALESCE(allowed.documents, '{}'::jsonb),
            'document_counts', jsonb_build_object('notes', allowed.notes,
                'handouts', allowed.handouts, 'knowledge', allowed.knowledge),
            'image_count', CASE WHEN COALESCE(p.copy,true) THEN COALESCE(allowed.images,0) END)
         FROM campaigns c LEFT JOIN campaign_access p
            ON (p.workspace_id, p.campaign_id, p.user_id)=(c.workspace_id,c.id,$2)
         CROSS JOIN LATERAL (
                SELECT jsonb_object_agg(d.id, d.version) AS documents,
                    count(*) FILTER (WHERE d.kind='note') AS notes,
                    count(*) FILTER (WHERE d.kind='handout') AS handouts,
                    count(*) FILTER (WHERE d.kind='knowledge') AS knowledge,
                    sum(CASE WHEN jsonb_typeof(d.body->'png')='string' THEN 1 ELSE 0 END +
                        CASE WHEN jsonb_typeof(d.body->'images')='array'
                            THEN jsonb_array_length(d.body->'images') ELSE 0 END) AS images
                FROM materials d
                WHERE (d.workspace_id,d.campaign_id)=(c.workspace_id,c.id)
                AND COALESCE(p.copy, true) AND d.allow_clone
                AND (d.author=$2 OR d.visibility='campaign'
                    OR (d.visibility='gm' AND EXISTS (SELECT FROM campaign_owner_gms g WHERE (g.workspace_id,g.campaign_id,g.user_id)=(c.workspace_id,c.id,$2)))
                    OR (d.visibility='selected' AND $2=ANY(d.recipients)))
            ) allowed
         WHERE c.workspace_id=$1 AND ($3::uuid[] IS NULL OR c.id=ANY($3))
            AND NOT (c.id=ANY($4)) ORDER BY c.id",
    )
    .bind(wid)
    .bind(user)
    .bind(m.visible_campaigns())
    .bind(&m.excluded)
    .fetch_all(&mut **tx)
    .await?;
    Ok(json!({"version":1, "account":user, "campaigns":campaigns}))
}

#[derive(Deserialize)]
pub(super) struct Page {
    after: Option<Uuid>,
    #[serde(default)]
    attachments: bool,
}

pub(super) async fn page(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Query(cursor): Query<Page>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, membership) = snapshot(&state, &user, wid).await?;
    let role = membership.check(cid, false)?;
    let policy = auth::access::Policy::load(&mut tx, wid, cid, user.id).await?;
    if !policy.copy {
        return Err(DENIED);
    }
    // Project only exportable fields, even for the GM. Never send a secret
    // block, discussion or recipient. Limit links to copyable peers and
    // pictures to the labelled bytes of the same cloneable revision.
    let mut rows: Vec<Value> = sqlx::query_scalar(
        "WITH permitted AS (
             SELECT id FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND allow_clone
             AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='owner')
                  OR (visibility='selected' AND $3=ANY(recipients)))
         )
         SELECT jsonb_strip_nulls(jsonb_build_object(
            'id',d.id,'version',d.version,'kind',d.kind,
            'title',d.body->'title','text',d.body->'text','tags',d.body->'tags',
            'category',d.body->'category','status',d.body->'status',
            'event_date',d.body->'event_date','event_end',d.body->'event_end',
            'progress',d.body->'progress',
            'attachments',CASE WHEN $6 THEN jsonb_build_object(
                'cover',d.body->'png',
                'images',(SELECT jsonb_agg(jsonb_build_object(
                    'id',label->'id','alt',label->'alt',
                    'png',d.body->'image_data'->(label->>'id')) ORDER BY ordinal)
                    FROM jsonb_array_elements(d.body->'images') WITH ORDINALITY AS pictures(label,ordinal))
            ) END,
            'related', (SELECT jsonb_agg(peer.id ORDER BY peer.id)
                        FROM jsonb_array_elements_text(d.body->'related') AS rel(link)
                        JOIN permitted peer ON peer.id=rel.link::uuid),
            'session',s.id,'line',CASE WHEN s.id IS NOT NULL THEN d.body->'line' END,
            'time',CASE WHEN s.id IS NOT NULL THEN d.body->'time' END,
            'citations',CASE WHEN s.id IS NOT NULL THEN d.body->'citations' END))
          FROM materials d JOIN permitted USING(id)
          LEFT JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=
            (d.workspace_id,d.campaign_id,(d.body->>'session')::uuid)
            AND NOT s.deleted AND s.summary->>'live'='false'
            AND s.version=(d.body->>'source_version')::bigint
          WHERE d.workspace_id=$1 AND d.campaign_id=$2
            AND ($5::uuid IS NULL OR d.id>$5) ORDER BY d.id LIMIT $7",
    )
    .bind(wid)
    .bind(cid)
    .bind(user.id)
    .bind(role)
    .bind(cursor.after)
    .bind(cursor.attachments)
    .bind(if cursor.attachments { 1_i64 } else { 8 })
    .fetch_all(&mut *tx)
    .await?;
    for row in &mut rows {
        let body = row.as_object_mut().ok_or(INVALID)?;
        if !body
            .get("session")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
            .is_some_and(|id| policy.can_cite(id))
        {
            for key in ["session", "line", "time", "citations"] {
                body.remove(key);
            }
        }
        if cursor.attachments {
            // Keep the material's own inline markers. The native renderer
            // resolves them strictly within this document, without any I/O.
            continue;
        }
        let text = body.get("text").and_then(Value::as_str).ok_or(INVALID)?;
        let text = text
            .lines()
            .map(|line| {
                if line.trim_start().starts_with("![[image:") {
                    "[Image omitted]"
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        body.insert("text".into(), Value::String(text));
    }
    Ok(Json(rows))
}
