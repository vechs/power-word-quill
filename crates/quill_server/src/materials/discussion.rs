//! Material conversations never confer additional access to a note or its source.
use super::*;
use crate::material_protocol::{COMMENT_PAGE, REACTIONS, valid_comment};

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/discussion",
            get(read),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/discussion/comments/{comment}",
            put(comment),
        )
        .route(
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/discussion/reactions",
            put(react),
        )
}

#[derive(Deserialize)]
pub(super) struct Thread {
    pub(super) wid: Uuid,
    pub(super) cid: Uuid,
    pub(super) id: Uuid,
}

impl Thread {
    // Recheck device, membership, campaign, visible material and its revision
    // in one transaction. Writers serialise on this material alone. Readers
    // keep a coherent snapshot through their three queries.
    async fn lock(
        &self,
        state: &AppState,
        user: &User,
        base: i64,
        write: bool,
    ) -> ApiResult<auth::Tx> {
        self.authorized(state, user, base, write)
            .await
            .map(|(tx, _)| tx)
    }

    pub(super) async fn authorized(
        &self,
        state: &AppState,
        user: &User,
        base: i64,
        write: bool,
    ) -> ApiResult<(auth::Tx, String)> {
        let (mut tx, role) = allowed(state, user, self.wid, self.cid).await?;
        if write && role == "viewer" {
            return Err(DENIED);
        }
        self.lock_revision(&mut tx, user, base, &role, write)
            .await?;
        Ok((tx, role))
    }

    pub(super) async fn lock_revision(
        &self,
        tx: &mut auth::Tx,
        user: &User,
        base: i64,
        role: &str,
        write: bool,
    ) -> ApiResult<()> {
        let lock = if write { "FOR UPDATE" } else { "FOR SHARE" };
        let version: i64 = sqlx::query_scalar(&format!(
            "SELECT version FROM materials
             WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND
             (author=$4 OR visibility='campaign' OR (visibility='gm' AND $5='gm')
              OR (visibility='selected' AND $4=ANY(recipients))) {lock}"
        ))
        .bind(self.wid)
        .bind(self.cid)
        .bind(self.id)
        .bind(user.id)
        .bind(role)
        .fetch_one(&mut **tx)
        .await?;
        if version != base {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Material changed. Reload before continuing.",
            ));
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Page {
    base: i64,
    #[serde(default)]
    after: i64,
}

async fn read(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Value>> {
    if page.after < 0 {
        return Err(INVALID);
    }
    let mut tx = thread.lock(&state, &user, page.base, false).await?;
    let Thread { wid, cid, id } = thread;
    let total: i64 = sqlx::query_scalar(
        "SELECT coalesce(max(seq), 0) FROM material_comments
         WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let comments: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',c.id,'seq',c.seq,'author',c.author,'text',c.body,
                                   'created_at',c.created_at,'reply_to',c.reply_to,'reply_to_seq',p.seq)
         FROM material_comments c LEFT JOIN material_comments p
           ON (c.workspace_id,c.campaign_id,c.material_id,c.reply_to)
            = (p.workspace_id,p.campaign_id,p.material_id,p.id)
         WHERE c.workspace_id=$1 AND c.campaign_id=$2 AND c.material_id=$3 AND c.seq>$4
         ORDER BY c.seq LIMIT $5"
    )
    .bind(wid).bind(cid).bind(id).bind(page.after)
    .bind(COMMENT_PAGE as i64)
    .fetch_all(&mut *tx).await?;
    let reactions: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('emoji',emoji,'count',count(*),'mine',bool_or(author=$4))
         FROM material_reactions WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3
         GROUP BY emoji ORDER BY emoji",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    let more = total - page.after > comments.len() as i64;
    Ok(Json(
        json!({"comments":comments, "more":more, "total":total, "reactions":reactions}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    base: i64,
    text: String,
    reply_to: Option<Uuid>,
}

async fn comment(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id, comment)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Json(body): Json<Comment>,
) -> ApiResult<Json<Value>> {
    if !valid_comment(&body.text) || body.reply_to == Some(comment) {
        return Err(INVALID);
    }
    let mut tx = Thread { wid, cid, id }
        .lock(&state, &user, body.base, true)
        .await?;
    if let Some(parent) = body.reply_to {
        sqlx::query(
            "SELECT 1 FROM material_comments
                     WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND id=$4",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(parent)
        .fetch_one(&mut *tx)
        .await?;
    }
    // Sequence numbers are per material so paging does not reveal activity
    // elsewhere. A committed retry must match author, text and parent.
    let result = sqlx::query(
        "INSERT INTO material_comments (workspace_id,campaign_id,material_id,id,author,body,reply_to,seq)
         SELECT $1,$2,$3,$4,$5,$6,$7,coalesce(max(seq),0)+1 FROM material_comments
         WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3
         ON CONFLICT (workspace_id,campaign_id,material_id,id) DO NOTHING"
    ).bind(wid).bind(cid).bind(id).bind(comment).bind(user.id).bind(&body.text)
      .bind(body.reply_to).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        let exact = sqlx::query(
            "SELECT 1 FROM material_comments WHERE workspace_id=$1 AND campaign_id=$2
             AND material_id=$3 AND id=$4 AND author=$5 AND body=$6 AND reply_to IS NOT DISTINCT FROM $7"
        ).bind(wid).bind(cid).bind(id).bind(comment).bind(user.id).bind(&body.text)
         .bind(body.reply_to).fetch_optional(&mut *tx).await?;
        if exact.is_none() {
            return Err(ApiError(StatusCode::CONFLICT, "Comment ID already in use."));
        }
    }
    if result.rows_affected() > 0 {
        crate::changes::workspace(&mut tx, wid).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true, "version":body.base})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reaction {
    base: i64,
    emoji: String,
    active: bool,
}

async fn react(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Json(body): Json<Reaction>,
) -> ApiResult<Json<Value>> {
    if !REACTIONS.contains(&body.emoji.as_str()) {
        return Err(INVALID);
    }
    let mut tx = thread.lock(&state, &user, body.base, true).await?;
    let sql = if body.active {
        "INSERT INTO material_reactions (workspace_id,campaign_id,material_id,author,emoji)
         VALUES ($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM material_reactions
         WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND author=$4 AND emoji=$5"
    };
    let result = sqlx::query(sql)
        .bind(thread.wid)
        .bind(thread.cid)
        .bind(thread.id)
        .bind(user.id)
        .bind(body.emoji)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() > 0 {
        crate::changes::workspace(&mut tx, thread.wid).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true, "version":body.base})))
}
