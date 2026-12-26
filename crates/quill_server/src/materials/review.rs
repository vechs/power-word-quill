//! A contribution is addressed to the author. Only the author can publish it.
//! Title and text are independent. No metadata is writable through these routes.
use super::{discussion::Thread, *};
mod combine;

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(
        "/workspaces/{wid}/campaigns/{cid}/materials/{id}/review",
        get(read).put(write),
    )
}

#[derive(Deserialize)]
struct Page {
    base: i64,
    before: Option<i64>,
    revision: Option<i64>,
    proposal: Option<Uuid>,
    alongside: Option<Uuid>,
}

async fn read(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Query(page): Query<Page>,
) -> ApiResult<Json<Value>> {
    let (mut tx, role) = thread.authorized(&state, &user, page.base, false).await?;
    if role == "viewer" {
        return Err(DENIED);
    }
    let Thread { wid, cid, id } = thread;
    let own: bool = sqlx::query_scalar(
        "SELECT author=$4 FROM materials WHERE (workspace_id,campaign_id,id)=($1,$2,$3)",
    )
    .bind(wid)
    .bind(cid)
    .bind(id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(second) = page.alongside {
        if !own {
            return Err(DENIED);
        }
        let first = page.proposal.ok_or(INVALID)?;
        let mut result = combine::combine(&mut tx, &thread, page.base, [first, second])
            .await?
            .patch;
        result["pair"] = json!([first, second]);
        return Ok(Json(result));
    }
    if let Some(revision) = page.revision {
        if !own {
            return Err(DENIED);
        }
        let content:Value=sqlx::query_scalar("SELECT jsonb_build_object('title',title,'text',body)
           FROM material_history WHERE (workspace_id,campaign_id,material_id,version)=($1,$2,$3,$4)")
           .bind(wid).bind(cid).bind(id).bind(revision).fetch_one(&mut *tx).await?;
        return Ok(Json(content));
    }
    if let Some(proposal) = page.proposal {
        let content:Value=sqlx::query_scalar("SELECT jsonb_build_object('title',title,'text',body)
           FROM material_proposals WHERE (workspace_id,campaign_id,material_id,id,base)=($1,$2,$3,$4,$5)
           AND ($6 OR proposer=$7)")
           .bind(wid).bind(cid).bind(id).bind(proposal).bind(page.base).bind(own).bind(user.id).fetch_one(&mut *tx).await?;
        return Ok(Json(content));
    }
    let proposals:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_object('id',p.id,'name',u.username,'at',submitted)
        FROM material_proposals p JOIN users u ON u.id=p.proposer WHERE (workspace_id,campaign_id,material_id,base)=($1,$2,$3,$4)
        AND ($5 OR proposer=$6) ORDER BY submitted")
        .bind(wid).bind(cid).bind(id).bind(page.base).bind(own).bind(user.id).fetch_all(&mut *tx).await?;
    let history: Vec<Value> = if own {
        sqlx::query_scalar("SELECT jsonb_build_object('revision',version,'at',changed_at,'name',u.username,'also',v.username,'restored_from',restored_from)
        FROM material_history h LEFT JOIN users u ON u.id=h.proposed_by LEFT JOIN users v ON v.id=h.also_proposed_by WHERE (workspace_id,campaign_id,material_id)=($1,$2,$3)
        AND version<$4 ORDER BY version DESC LIMIT 25")
            .bind(wid).bind(cid).bind(id).bind(page.before.unwrap_or(i64::MAX)).fetch_all(&mut *tx).await?
    } else {
        vec![]
    };
    Ok(Json(json!({"proposals":proposals,"history":history})))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Propose {
        base: i64,
        title: Option<String>,
        text: Option<String>,
    },
    Withdraw {
        base: i64,
        proposal: Uuid,
    },
    Decide {
        base: i64,
        proposal: Uuid,
        title: bool,
        text: bool,
    },
    Combine {
        base: i64,
        pair: [Uuid; 2],
    },
    Restore {
        base: i64,
        revision: i64,
        title: bool,
        text: bool,
    },
}

async fn write(
    State(state): State<AppState>,
    user: User,
    Path(thread): Path<Thread>,
    Json(action): Json<Change>,
) -> ApiResult<Json<Value>> {
    use Change::*;
    let base = match action {
        Propose { base, .. }
        | Withdraw { base, .. }
        | Decide { base, .. }
        | Combine { base, .. }
        | Restore { base, .. } => base,
    };
    let Thread { wid, cid, id } = thread;
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    if role == "viewer" {
        return Err(DENIED);
    }
    // Lock a cited session before the resource, in the same order as a
    // standard edit. The material lock below rechecks the exact revision.
    let cited: Option<i64> = if matches!(action, Decide { .. } | Restore { .. } | Combine { .. }) {
        sqlx::query_scalar("SELECT s.version FROM sessions s JOIN materials m
          ON (s.workspace_id,s.campaign_id,s.id::text)=(m.workspace_id,m.campaign_id,m.body->>'session')
          WHERE (m.workspace_id,m.campaign_id,m.id,m.author,m.version)=($1,$2,$3,$4,$5)
          AND NOT EXISTS(SELECT FROM campaign_access p WHERE (p.workspace_id,p.campaign_id,p.user_id)=($1,$2,$4)
          AND (NOT p.transcript OR NOT p.copy OR (p.sessions IS NOT NULL AND NOT s.id=ANY(p.sessions))))
          AND NOT s.deleted FOR SHARE OF s")
            .bind(wid).bind(cid).bind(id).bind(user.id).bind(base).fetch_optional(&mut *tx).await?
    } else {
        None
    };
    thread
        .lock_revision(&mut tx, &user, base, &role, true)
        .await?;
    let (own,restricted,gm,current):(bool,bool,bool,Value)=sqlx::query_as(
        "SELECT author=$4,kind='handout' OR COALESCE(body->>'status'='confirmed',false),visibility='gm',
           body - 'png' - 'image_data' - 'secrets' FROM materials WHERE (workspace_id,campaign_id,id)=($1,$2,$3)")
        .bind(wid).bind(cid).bind(id).bind(user.id).fetch_one(&mut *tx).await?;
    let mut version = base;
    let mut credit = None;
    let mut also: Option<Uuid> = None;
    let mut restored = None;
    let mut patch = json!({});
    match action {
        Propose { title, text, .. } => {
            if own {
                return Err(DENIED);
            }
            if title.is_none() && text.is_none()
                || title.as_deref().is_some_and(|s| {
                    s.trim().is_empty()
                        || s.len() > 240
                        || s.contains('\0')
                        || current["title"] == s
                })
                || text.as_deref().is_some_and(|s| {
                    s.trim().is_empty()
                        || s.len() > 1_048_576
                        || s.contains('\0')
                        || current["text"] == s
                })
            {
                return Err(INVALID);
            }
            sqlx::query("INSERT INTO material_proposals(workspace_id,campaign_id,material_id,id,proposer,base,title,body)
               VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
                .bind(wid).bind(cid).bind(id).bind(Uuid::new_v4()).bind(user.id).bind(base).bind(title).bind(text).execute(&mut *tx).await?;
        }
        Withdraw { proposal, .. } => {
            sqlx::query("DELETE FROM material_proposals WHERE (workspace_id,campaign_id,material_id,id,base,proposer)=($1,$2,$3,$4,$5,$6) RETURNING id")
              .bind(wid).bind(cid).bind(id).bind(proposal).bind(base).bind(user.id).fetch_one(&mut *tx).await?;
        }
        Decide {
            proposal,
            title,
            text,
            ..
        } => {
            if !own {
                return Err(DENIED);
            }
            let (source,name,body):(Uuid,Option<String>,Option<String>)=sqlx::query_as(
                "DELETE FROM material_proposals WHERE (workspace_id,campaign_id,material_id,id,base)=($1,$2,$3,$4,$5)
                 RETURNING proposer,title,body")
                .bind(wid).bind(cid).bind(id).bind(proposal).bind(base).fetch_one(&mut *tx).await?;
            credit = Some(source);
            if title {
                patch["title"] = json!(name.ok_or(INVALID)?);
            }
            if text {
                patch["text"] = json!(body.ok_or(INVALID)?);
            }
        }
        Combine { pair, .. } => {
            if !own {
                return Err(DENIED);
            }
            let result = combine::combine(&mut tx, &thread, base, pair).await?;
            credit = Some(result.first);
            also = Some(result.second);
            patch = result.patch;
        }
        Restore {
            revision,
            title,
            text,
            ..
        } => {
            if !own {
                return Err(DENIED);
            }
            let (name,body):(String,String)=sqlx::query_as(
                "SELECT title,body FROM material_history WHERE (workspace_id,campaign_id,material_id,version)=($1,$2,$3,$4)")
                .bind(wid).bind(cid).bind(id).bind(revision).fetch_one(&mut *tx).await?;
            restored = Some(revision);
            if title && current["title"] != name {
                patch["title"] = json!(name);
            }
            if text && current["text"] != body {
                patch["text"] = json!(body);
            }
            if patch == json!({}) {
                return Err(INVALID);
            }
        }
    }
    if patch != json!({}) {
        if (restricted && !matches!(role.as_str(), "owner" | "gm" | "editor"))
            || (gm && role != "gm")
        {
            return Err(DENIED);
        }
        if current["source_version"]
            .as_i64()
            .is_some_and(|version| Some(version) != cited)
        {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "Source session changed. Reload the transcript.",
            ));
        }
        version = sqlx::query_scalar(
            "UPDATE materials SET version=version+1, body=body||$6::jsonb
            WHERE (workspace_id,campaign_id,id,author,version)=($1,$2,$3,$4,$5) RETURNING version",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(user.id)
        .bind(base)
        .bind(patch)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE material_history SET proposed_by=$5, restored_from=$6, also_proposed_by=$7 WHERE
            (workspace_id,campaign_id,material_id,version)=($1,$2,$3,$4) RETURNING version",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(version)
        .bind(credit)
        .bind(restored)
        .bind(also)
        .fetch_one(&mut *tx)
        .await?;
    }
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"version":version})))
}
