//! Explicit, detached GM-to-GM transfers. The picker is a point-in-time hint.
//! Recheck both grants and revisions in the same transaction as the new draft.
use super::*;
use auth::access::Policy;

pub(super) async fn allow_export(tx: &mut auth::Tx, w: Uuid, c: Uuid, u: Uuid) -> ApiResult<()> {
    if !Policy::load(tx, w, c, u).await?.copy {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) async fn destinations(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, user) = user.begin(&state.pool).await?;
    lock_campaign(&mut tx, &user, wid, cid).await?;
    allow_export(&mut tx, wid, cid, user.id).await?;
    let (system, _) = current(&mut tx, wid, cid).await?;
    // Follow Membership::check for campaign-specific rejoins. Only the target
    // identity and revision leave PostgreSQL, never its drafts or relay hints.
    let rows=sqlx::query_scalar(
        "SELECT jsonb_build_object('workspace_id',w.id,'workspace',w.name,
           'campaign_id',c.id,'campaign',c.name,'system',z.system,'revision',z.revision)
         FROM memberships m
         JOIN workspaces w ON w.id=m.workspace_id
         JOIN campaigns c ON c.workspace_id=w.id
         JOIN campaign_wizards z ON (z.workspace_id,z.campaign_id)=(w.id,c.id)
         LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(w.id,c.id,m.user_id)
         LEFT JOIN campaign_access a ON (a.workspace_id,a.campaign_id,a.user_id)=(w.id,c.id,m.user_id)
         WHERE m.user_id=$1 AND (w.id,c.id)<>($2,$3) AND z.system=$4
           AND (m.campaign_id IS NULL OR m.campaign_id=c.id OR d.rejoined_as IS NOT NULL)
           AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
           AND (coalesce(d.rejoined_as,m.role)='gm' OR EXISTS(SELECT FROM campaign_owner_gms g
             WHERE (g.workspace_id,g.campaign_id,g.user_id)=(w.id,c.id,m.user_id)))
           AND NOT EXISTS(SELECT FROM deleted_campaigns WHERE workspace_id=w.id AND campaign_id=c.id)
           AND (a.user_id IS NULL OR (a.copy AND a.edit))
           AND public.pwq_wizard_allowed(coalesce(
                (SELECT user_id FROM campaign_owners WHERE workspace_id=w.id AND campaign_id=c.id),
                (SELECT user_id FROM memberships WHERE workspace_id=w.id AND role='owner')), $5)
           AND NOT EXISTS(SELECT FROM wizard_drafts WHERE workspace_id=w.id AND campaign_id=c.id OFFSET 99)
         ORDER BY w.name,c.name,w.id,c.id")
        .bind(user.id).bind(wid).bind(cid).bind(system).bind(REQUIRE_PLAN.get()!=Some(&false))
        .fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    base: i64,
    id: Uuid,
    workspace_id: Uuid,
    campaign_id: Uuid,
    target_base: i64,
}

pub(super) async fn transfer(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<Transfer>,
) -> ApiResult<Json<Value>> {
    let (mut tx, user) = user.begin(&state.pool).await?;
    let source = (wid, cid);
    let target = (body.workspace_id, body.campaign_id);
    if source == target {
        return Err(INVALID);
    }
    // Identical lock order even for simultaneous transfers A -> B and B -> A.
    let mut scopes = [source, target];
    scopes.sort_unstable();
    for (workspace, campaign) in scopes {
        lock_campaign(&mut tx, &user, workspace, campaign).await?;
    }
    allow_export(&mut tx, wid, cid, user.id).await?;
    let grant = Policy::load(&mut tx, target.0, target.1, user.id).await?;
    if !(grant.edit && grant.copy) {
        return Err(DENIED);
    }
    let (system, revision) = current(&mut tx, wid, cid).await?;
    if revision != body.base {
        return Err(STALE);
    }
    let (draft, origin, status, collection, sources): (Value, String, String, String, Value) =
        sqlx::query_as(
            "SELECT draft,origin,status,collection,game_sources FROM wizard_drafts
         WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND system=$4",
        )
        .bind(wid)
        .bind(cid)
        .bind(body.id)
        .bind(system)
        .fetch_one(&mut *tx)
        .await?;
    citations::recheck(&mut tx, wid, cid, user.id, body.id).await?;
    // insert_draft checks the target ruleset, revision and capacity, generates
    // a fresh local identifier and accepts no out-of-band document metadata.
    let id = insert_draft(
        &mut tx,
        target.0,
        target.1,
        body.target_base,
        &draft,
        Placement {
            origin: &origin,
            status: &status,
            collection: &collection,
        },
    )
    .await?;
    rights::export(&sources)?;
    sqlx::query("UPDATE wizard_drafts SET detached_copy=true,game_sources=$4 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3")
        .bind(target.0).bind(target.1).bind(id).bind(sources).execute(&mut *tx).await?;
    // A detached copy includes the image. Grants never cross campaigns.
    sqlx::query(
        "INSERT INTO wizard_artwork(workspace_id,campaign_id,id,png,sha256)
        SELECT $4,$5,$6,png,sha256 FROM wizard_artwork
        WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3",
    )
    .bind(wid)
    .bind(cid)
    .bind(body.id)
    .bind(target.0)
    .bind(target.1)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(json!({"id":id,"revision":body.target_base+1})))
}
