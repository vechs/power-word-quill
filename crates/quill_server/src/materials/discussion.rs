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
            "/workspaces/{wid}/campaigns/{cid}/materials/{id}/discussion/preferences",
            put(preferences),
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
    // keep a coherent snapshot through all queries.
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
        macro_rules! revision {
            ($lock:literal) => {
                concat!(
                    "SELECT version FROM materials
             WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND
             (author=$4 OR visibility='campaign' OR (visibility='gm' AND $5='gm')
              OR (visibility='selected' AND $4=ANY(recipients))) ",
                    $lock
                )
            };
        }
        let version: i64 = sqlx::query_scalar(if write {
            revision!("FOR UPDATE")
        } else {
            revision!("FOR SHARE")
        })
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
    let following: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM material_watches
           WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND user_id=$4)",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    let comments: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',c.id,'seq',c.seq,'author',c.author,'text',c.body,
                                   'created_at',c.created_at,'reply_to',c.reply_to,'reply_to_seq',p.seq,
                                   'reactions', (SELECT coalesce(jsonb_agg(r ORDER BY r.emoji),'[]'::jsonb) FROM (
                                       SELECT emoji,count(*) AS count,bool_or(author=$6) AS mine
                                       FROM material_reactions
                                       WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND comment_id=c.id
                                       GROUP BY emoji) r),
                                   'unread',a.comment_id IS NOT NULL,
                                   'mentioned',a.comment_id IS NOT NULL AND c.mention IS NOT DISTINCT FROM $6)
         FROM material_comments c LEFT JOIN material_comments p
           ON (c.workspace_id,c.campaign_id,c.material_id,c.reply_to)
            = (p.workspace_id,p.campaign_id,p.material_id,p.id)
         LEFT JOIN material_alerts a ON
            (a.workspace_id,a.campaign_id,a.material_id,a.comment_id,a.user_id)
            = (c.workspace_id,c.campaign_id,c.material_id,c.id,$6)
         WHERE c.workspace_id=$1 AND c.campaign_id=$2 AND c.material_id=$3 AND c.seq>$4
         ORDER BY c.seq LIMIT $5"
    )
    .bind(wid).bind(cid).bind(id).bind(page.after)
    .bind(COMMENT_PAGE as i64).bind(user.id)
    .fetch_all(&mut *tx).await?;
    let reactions: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('emoji',emoji,'count',count(*),'mine',bool_or(author=$4))
         FROM material_reactions WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND comment_id IS NULL
         GROUP BY emoji ORDER BY emoji",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    let more = total - page.after > comments.len() as i64;
    // Older mobile readers validate the fixed palette before accepting a thread.
    let (defaults, extras): (Vec<_>, Vec<_>) = reactions
        .into_iter()
        .partition(|r| r["emoji"].as_str().is_some_and(|v| REACTIONS.contains(&v)));
    let mut page = json!({"following":following,"comments":comments,"more":more,"total":total,"reactions":defaults});
    if !extras.is_empty() {
        page["extra_reactions"] = Value::Array(extras);
    }
    let custom: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2)",
    )
    .bind(wid)
    .bind(cid)
    .fetch_one(&mut *tx)
    .await?;
    if custom {
        page["has_campaign_emojis"] = Value::Bool(true);
    }
    Ok(Json(page))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Comment {
    base: i64,
    text: String,
    reply_to: Option<Uuid>,
    mention: Option<Uuid>,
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
    // elsewhere. A committed retry must match author, text, parent and mention.
    let result = sqlx::query(
        "INSERT INTO material_comments (workspace_id,campaign_id,material_id,id,author,body,reply_to,mention,seq)
         SELECT $1,$2,$3,$4,$5,$6,$7,$8,coalesce(max(seq),0)+1 FROM material_comments
         WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3
         ON CONFLICT (workspace_id,campaign_id,material_id,id) DO NOTHING"
    ).bind(wid).bind(cid).bind(id).bind(comment).bind(user.id).bind(&body.text)
      .bind(body.reply_to).bind(body.mention).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        let exact = sqlx::query(
            "SELECT 1 FROM material_comments WHERE workspace_id=$1 AND campaign_id=$2
             AND material_id=$3 AND id=$4 AND author=$5 AND body=$6 AND reply_to IS NOT DISTINCT FROM $7
             AND mention IS NOT DISTINCT FROM $8"
        ).bind(wid).bind(cid).bind(id).bind(comment).bind(user.id).bind(&body.text)
         .bind(body.reply_to).bind(body.mention).fetch_optional(&mut *tx).await?;
        if exact.is_none() {
            return Err(ApiError(StatusCode::CONFLICT, "Comment ID already in use."));
        }
    } else {
        // Check the recipient's current access while holding the workspace
        // and material locks. Do not disclose delivery or the recipient list
        // to the sender. A mention and a subscription create just one alert.
        // Membership removal locks the recipient before updating materials.
        // Skip anyone being revoked instead of reversing that lock order.
        sqlx::query(
            "INSERT INTO material_alerts(workspace_id,campaign_id,material_id,user_id,comment_id)
             SELECT $1,$2,$3,m.user_id,$4
             FROM memberships m JOIN materials t ON (t.workspace_id,t.campaign_id,t.id)=($1,$2,$3)
             LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=($1,$2,m.user_id)
             LEFT JOIN material_watches w ON (w.workspace_id,w.campaign_id,w.material_id,w.user_id)=($1,$2,$3,m.user_id)
             WHERE m.workspace_id=$1 AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp()) AND m.user_id<>$5 AND (m.user_id=$6 OR w.user_id IS NOT NULL)
               AND (m.campaign_id IS NULL OR m.campaign_id=$2 OR d.rejoined_as IS NOT NULL)
               AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
               AND (m.user_id=t.author OR t.visibility='campaign'
                    OR (t.visibility='gm' AND (COALESCE(d.rejoined_as,m.role)='gm' OR EXISTS(
                         SELECT FROM campaign_owner_gms g WHERE (g.workspace_id,g.campaign_id,g.user_id)=($1,$2,m.user_id))))
                    OR (t.visibility='selected' AND m.user_id=ANY(t.recipients)))
             ORDER BY m.user_id FOR SHARE OF m SKIP LOCKED",
        ).bind(wid).bind(cid).bind(id).bind(comment).bind(user.id).bind(body.mention)
         .execute(&mut *tx).await?;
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
    comment_id: Option<Uuid>,
    active: bool,
}

async fn react(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Json(body): Json<Reaction>,
) -> ApiResult<Json<Value>> {
    let mut tx = thread.lock(&state, &user, body.base, true).await?;
    let Thread { wid, cid, id } = thread;
    if let Some(comment) = body.comment_id {
        sqlx::query("SELECT 1 FROM material_comments WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND id=$4")
            .bind(wid).bind(cid).bind(id).bind(comment).fetch_one(&mut *tx).await?;
    }
    if let Some(name) = body
        .emoji
        .strip_prefix(':')
        .and_then(|v| v.strip_suffix(':'))
    {
        sqlx::query("SELECT 1 FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2 AND name=$3 FOR SHARE")
            .bind(wid).bind(cid).bind(name).fetch_one(&mut *tx).await?;
    } else if !crate::material_protocol::system_emoji(&body.emoji) {
        return Err(INVALID);
    }
    if body.active {
        // The material lock serialises this bound. Always allow reuse of an existing reaction.
        let other: i64 = sqlx::query_scalar(
            "SELECT count(DISTINCT emoji) FROM material_reactions
            WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3
            AND comment_id IS NOT DISTINCT FROM $4 AND emoji<>$5",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(body.comment_id)
        .bind(&body.emoji)
        .fetch_one(&mut *tx)
        .await?;
        if other >= 64 {
            return Err(ApiError(StatusCode::CONFLICT, "Reaction limit reached."));
        }
    }
    let sql = if body.active {
        "INSERT INTO material_reactions (workspace_id,campaign_id,material_id,author,emoji,comment_id)
         VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM material_reactions
         WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND author=$4 AND emoji=$5 AND comment_id IS NOT DISTINCT FROM $6"
    };
    let result = sqlx::query(sql)
        .bind(thread.wid)
        .bind(thread.cid)
        .bind(thread.id)
        .bind(user.id)
        .bind(body.emoji)
        .bind(body.comment_id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() > 0 {
        crate::changes::workspace(&mut tx, thread.wid).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true, "version":body.base})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    base: i64,
    following: Option<bool>,
    through: Option<Uuid>,
}

async fn preferences(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Json(body): Json<Preferences>,
) -> ApiResult<Json<Value>> {
    if body.following.is_none() && body.through.is_none() {
        return Err(INVALID);
    }
    // Readers, including viewers, can manage only their own preferences.
    // Serialise with new posts and audience changes on the same material.
    let Thread { wid, cid, id } = thread;
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    thread
        .lock_revision(&mut tx, &user, body.base, &role, true)
        .await?;
    let mut changed = false;
    if let Some(following) = body.following {
        let sql = if following {
            "INSERT INTO material_watches(workspace_id,campaign_id,material_id,user_id)
             VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM material_watches WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND user_id=$4"
        };
        changed = sqlx::query(sql)
            .bind(wid)
            .bind(cid)
            .bind(id)
            .bind(user.id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0;
    }
    if let Some(comment) = body.through {
        // Anchor by immutable comment ID so a late acknowledgement never
        // dismisses a newer post or anything from another thread.
        let seq: i64 = sqlx::query_scalar(
            "SELECT seq FROM material_comments WHERE workspace_id=$1 AND campaign_id=$2 AND material_id=$3 AND id=$4",
        ).bind(wid).bind(cid).bind(id).bind(comment).fetch_one(&mut *tx).await?;
        changed |= sqlx::query(
            "DELETE FROM material_alerts a USING material_comments c
             WHERE (a.workspace_id,a.campaign_id,a.material_id,a.user_id)=($1,$2,$3,$4)
              AND (a.workspace_id,a.campaign_id,a.material_id,a.comment_id)=(c.workspace_id,c.campaign_id,c.material_id,c.id)
              AND c.seq<=$5",
        ).bind(wid).bind(cid).bind(id).bind(user.id).bind(seq)
         .execute(&mut *tx).await?.rows_affected()>0;
    }
    if changed {
        crate::changes::account(&mut tx, user.id).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({"ok":true,"version":body.base})))
}
