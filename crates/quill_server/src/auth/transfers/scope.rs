//! Move the data, never a user's login or a workspace grant. Only the
//! original workspace can recover its prior permissions on a declined offer.
use super::*;

// Fixed server-owned table identifiers. No request fields enter SQL text.
// The order matters when restoring narrower exceptions and scoped players.
macro_rules! reservation {
    ($table:literal, $($guard:expr),*) => {
        (concat!("WITH removed AS (DELETE FROM ",$table," WHERE workspace_id=$1 AND campaign_id=$2 RETURNING *)
          UPDATE campaign_transfers SET restore=restore || jsonb_build_object('",$table,"',(SELECT jsonb_agg(r) FROM removed r))
          WHERE workspace_id=$1 AND campaign_id=$2 AND EXISTS (SELECT FROM removed)"),
         concat!("INSERT INTO ",$table," SELECT r.* FROM campaign_transfers t,
            LATERAL jsonb_populate_recordset(NULL::",$table,", t.restore->'",$table,"') r
            WHERE t.workspace_id=$1 AND t.campaign_id=$2", $($guard),*))
    }
}
macro_rules! member {
    ($field:literal) => {
        concat!(
            " AND EXISTS(SELECT FROM memberships WHERE workspace_id=$1 AND user_id=r.",
            $field,
            ")"
        )
    };
}
const LOCAL: &[(&str, &str)] = &[
    reservation!("campaign_departures", member!("user_id")),
    reservation!("campaign_access", member!("user_id")),
    reservation!(
        "campaign_players",
        member!("user_id"),
        " AND EXISTS(SELECT FROM players WHERE user_id=r.user_id AND id=r.player_id)"
    ),
    reservation!("campaign_preferences", member!("author")),
    reservation!("saved_searches", member!("user_id")),
    reservation!("material_watches", member!("user_id")),
    reservation!("material_alerts", member!("user_id")),
    reservation!("review_budgets", member!("recipient"), member!("payer")),
    reservation!("campaign_relays", ""),
];

pub(super) async fn suspend(tx: &mut Tx, wid: Uuid, cid: Uuid) -> ApiResult<()> {
    for &(statement, _) in LOCAL {
        sqlx::query(statement)
            .bind(wid)
            .bind(cid)
            .execute(&mut **tx)
            .await?;
    }
    // Return completed work to the original author only on rollback. An
    // expired lease must never be requeued after a transfer is cancelled.
    sqlx::query(
        "WITH history AS (
        DELETE FROM intelligence_runs WHERE workspace_id=$1 AND campaign_id=$2 RETURNING *)
        INSERT INTO campaign_transfer_reviews SELECT t.id,$1,h.requester,to_jsonb(h)
        FROM history h JOIN campaign_transfers t USING (workspace_id,campaign_id)
        WHERE h.status NOT IN ('queued','running')",
    )
    .bind(wid)
    .bind(cid)
    .execute(&mut **tx)
    .await?;
    // Preserve grants to other campaigns. A nil scope gives no workspace
    // default, whereas NULL would accidentally broaden access.
    for sql in [
        "UPDATE memberships SET campaign_id='00000000-0000-0000-0000-000000000000'
            WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM invitations WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM public_handouts WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM wizard_keys WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM extension_deliveries WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM review_presence WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM microphone_rooms WHERE workspace_id=$1 AND campaign_id=$2",
        "UPDATE wizard_artwork SET transfer=NULL,issuer_device=NULL,expires=NULL,revision=NULL,relay_revision=NULL
            WHERE workspace_id=$1 AND campaign_id=$2",
    ] {
        sqlx::query(sql).bind(wid).bind(cid).execute(&mut **tx).await?;
    }
    sqlx::query("DELETE FROM streams WHERE path LIKE $1")
        .bind(format!("/api/v1/workspaces/{wid}/sessions/{cid}/%"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn move_content(tx: &mut Tx, from: Uuid, cid: Uuid, to: Uuid) -> ApiResult<()> {
    // Keep upload IDs and immutable object keys. Move only their database
    // parents. Verify the entire composite FK graph before releasing locks.
    sqlx::query("SET CONSTRAINTS ALL DEFERRED")
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "UPDATE campaigns SET workspace_id=$3 WHERE workspace_id=$1 AND id=$2 RETURNING id",
    )
    .bind(from)
    .bind(cid)
    .bind(to)
    .fetch_one(&mut **tx)
    .await?;
    // Only pre-staging releases have delegated ownership rows.
    sqlx::query("WITH old AS (DELETE FROM campaign_owners WHERE workspace_id=$1 AND campaign_id=$2 RETURNING user_id)
          UPDATE campaign_transfers SET restore=restore || jsonb_build_object('legacy',true)
          WHERE workspace_id=$1 AND campaign_id=$2 AND EXISTS (SELECT FROM old)")
        .bind(from).bind(cid).execute(&mut **tx).await?;
    // Move the invalidation journal first. Row triggers subsequently advance
    // stamps for each moved record in the new scope.
    macro_rules! moved {
        ($($table:literal),* $(,)?) => {[$(concat!("UPDATE ",$table," SET workspace_id=$3 WHERE workspace_id=$1 AND campaign_id=$2")),*]};
    }
    for statement in moved![
        "replication_heads",
        "sessions",
        "inference_jobs",
        "job_submissions",
        "revisions",
        "transcript_search",
        "session_annotations",
        "audio_uploads",
        "audio_tracks",
        "room_rolls",
        "campaign_emojis",
        "materials",
        "material_history",
        "material_comments",
        "material_reactions",
        "deleted_material_versions",
        "campaign_wizards",
        "wizard_drafts",
        "wizard_artwork",
        "campaign_resources",
        "private_speaker_bindings",
        "document_defaults",
    ] {
        sqlx::query(statement)
            .bind(from)
            .bind(cid)
            .bind(to)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn restore(tx: &mut Tx, wid: Uuid, cid: Uuid) -> ApiResult<()> {
    for sql in [
        "DELETE FROM deleted_campaigns WHERE workspace_id=$1 AND campaign_id=$2",
        "UPDATE memberships m SET campaign_id=$2 FROM campaign_transfers t
          WHERE t.workspace_id=$1 AND t.campaign_id=$2 AND m.workspace_id=$1 AND m.user_id=ANY(t.scoped)
          AND m.campaign_id='00000000-0000-0000-0000-000000000000'",
        "INSERT INTO campaign_owners SELECT workspace_id,campaign_id,sender FROM campaign_transfers
          WHERE workspace_id=$1 AND campaign_id=$2 AND restore ? 'legacy'",
    ] {
        sqlx::query(sql).bind(wid).bind(cid).execute(&mut **tx).await?;
    }
    for &(_, statement) in LOCAL {
        sqlx::query(statement)
            .bind(wid)
            .bind(cid)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query(
        "INSERT INTO intelligence_runs SELECT r.*
        FROM campaign_transfers t JOIN campaign_transfer_reviews h ON h.transfer=t.id,
        LATERAL jsonb_populate_record(NULL::intelligence_runs,h.run) r
        WHERE t.workspace_id=$1 AND t.campaign_id=$2
        ON CONFLICT (workspace_id,requester,operation_id) DO NOTHING",
    )
    .bind(wid)
    .bind(cid)
    .execute(&mut **tx)
    .await?;
    // A legacy offer may have started before the owner-only migration.
    sqlx::query("INSERT INTO campaign_departures(workspace_id,campaign_id,user_id)
        SELECT $1,$2,m.user_id FROM memberships m JOIN campaign_owners o ON o.workspace_id=m.workspace_id
        WHERE m.workspace_id=$1 AND o.campaign_id=$2 AND m.role='owner' AND m.user_id<>o.user_id
        ON CONFLICT DO NOTHING")
        .bind(wid).bind(cid).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn finish(
    tx: &mut Tx,
    source: Uuid,
    cid: Uuid,
    target: Uuid,
    recipient: Uuid,
) -> ApiResult<()> {
    // Workers and prompts belong to the old workspace. Discard their
    // history before the accepting transaction can make the move visible.
    for statement in [
        "DELETE FROM job_submissions WHERE workspace_id=$1 AND campaign_id=$2",
        "DELETE FROM inference_jobs WHERE workspace_id=$1 AND campaign_id=$2",
    ] {
        sqlx::query(statement)
            .bind(target)
            .bind(cid)
            .execute(&mut **tx)
            .await?;
    }
    // Never import a permission via the destination workspace default.
    sqlx::query("INSERT INTO campaign_departures(workspace_id,campaign_id,user_id)
       SELECT workspace_id,$2,user_id FROM memberships WHERE workspace_id=$1 AND user_id<>$3 AND campaign_id IS NULL")
        .bind(target).bind(cid).bind(recipient).execute(&mut **tx).await?;
    sqlx::query("DELETE FROM memberships m USING campaign_transfers t
        WHERE t.workspace_id=$1 AND t.campaign_id=$2 AND m.workspace_id=$1 AND m.user_id=ANY(t.scoped)
          AND m.campaign_id='00000000-0000-0000-0000-000000000000'
          AND NOT EXISTS(SELECT FROM campaign_departures d WHERE d.workspace_id=$1 AND d.user_id=m.user_id AND d.rejoined_as IS NOT NULL)
          AND NOT EXISTS(SELECT FROM campaign_owners o WHERE o.workspace_id=$1 AND o.user_id=m.user_id)")
        .bind(source).bind(cid).execute(&mut **tx).await?;
    Ok(())
}
