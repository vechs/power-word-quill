//! Campaign owners can narrow a member's session access without changing
//! their workspace role or the independently shared Notebook audience.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    #[serde(deserialize_with = "Option::deserialize")]
    revision: Option<Uuid>,
    role: String,
    // Require both lists in PUT requests. A missing key must not accidentally
    // grant every future session or track when replacing a policy.
    #[serde(deserialize_with = "Option::deserialize")]
    sessions: Option<Vec<Uuid>>,
    #[serde(deserialize_with = "Option::deserialize")]
    tracks: Option<Vec<String>>,
    transcript: bool,
    audio: bool,
    copy: bool,
    edit: bool,
    publish: bool,
}

#[derive(Deserialize)]
pub(crate) struct Policy {
    sessions: Option<Vec<Uuid>>,
    tracks: Option<Vec<String>>,
    pub(crate) transcript: bool,
    audio: bool,
    pub(crate) copy: bool,
    pub(crate) edit: bool,
    pub(crate) publish: bool,
}

impl Policy {
    // The caller must hold User::workspace or User::lock_workspace and
    // validate membership scope first. Ownership transfers remove old rules.
    pub(crate) async fn load(tx: &mut Tx, w: Uuid, c: Uuid, u: Uuid) -> ApiResult<Self> {
        let row = sqlx::query_scalar::<_,sqlx::types::Json<Self>>(
            "SELECT to_jsonb(p) FROM campaign_access p WHERE (workspace_id,campaign_id,user_id)=($1,$2,$3)")
            .bind(w).bind(c).bind(u).fetch_optional(&mut **tx).await?;
        Ok(row.map(|p| p.0).unwrap_or(Self {
            sessions: None,
            tracks: None,
            transcript: true,
            audio: true,
            copy: true,
            edit: true,
            publish: false,
        }))
    }

    pub(crate) fn visible(&self, session: Uuid) -> bool {
        self.sessions
            .as_ref()
            .is_none_or(|ids| ids.contains(&session))
    }
    pub(crate) fn can_cite(&self, session: Uuid) -> bool {
        self.transcript && self.copy && self.visible(session)
    }
    pub(crate) fn session(&self, session: Uuid, write: bool) -> ApiResult<()> {
        if !self.visible(session) {
            return Err(MISSING);
        }
        if write && !self.edit {
            return Err(DENIED);
        }
        Ok(())
    }
    pub(crate) fn new_track(&self) -> ApiResult<()> {
        if self.audio && self.tracks.is_none() {
            Ok(())
        } else {
            Err(DENIED)
        }
    }
    pub(crate) fn track(&self, name: &str) -> ApiResult<()> {
        if self.audio
            && self
                .tracks
                .as_ref()
                .is_none_or(|tracks| tracks.iter().any(|n| n == name))
        {
            Ok(())
        } else {
            Err(DENIED)
        }
    }
    pub(crate) fn job(&self, track: Option<&str>) -> ApiResult<()> {
        if !(self.transcript && self.copy && self.edit) {
            return Err(DENIED);
        }
        if let Some(track) = track {
            self.track(track)?;
        }
        Ok(())
    }
}

fn check_owner(m: &Membership, cid: Uuid) -> ApiResult<()> {
    m.check(cid, false)?;
    if !m.owns(cid) {
        return Err(DENIED);
    }
    Ok(())
}

const MEMBERS:&str="SELECT jsonb_build_object('user_id',m.user_id,'name',u.username,
    'role',coalesce(d.rejoined_as,m.role),
    'role_source',CASE WHEN d.rejoined_as IS NOT NULL OR m.campaign_id IS NOT NULL THEN 'campaign' ELSE 'workspace' END,
    'guest_until',m.guest_until,'policy',to_jsonb(p)-'workspace_id'-'campaign_id'-'user_id')
    FROM memberships m JOIN users u ON u.id=m.user_id
    LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=($1,$2,m.user_id)
    LEFT JOIN campaign_access p ON (p.workspace_id,p.campaign_id,p.user_id)=($1,$2,m.user_id)
    WHERE m.workspace_id=$1 AND (m.guest_until IS NULL OR m.guest_until>clock_timestamp()) AND (m.campaign_id IS NULL OR m.campaign_id=$2 OR d.rejoined_as IS NOT NULL)
    AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
    AND coalesce(d.rejoined_as,m.role)<>'owner' AND NOT EXISTS(
        SELECT FROM campaign_owners o WHERE (o.workspace_id,o.campaign_id,o.user_id)=($1,$2,m.user_id))
    AND ($3::uuid IS NULL OR m.user_id=$3) ORDER BY u.username";

pub(super) async fn list(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let (mut tx, m) = user.workspace(&state.pool, wid).await?;
    check_owner(&m, cid)?;
    let members: Vec<Value> = sqlx::query_scalar(MEMBERS)
        .bind(wid)
        .bind(cid)
        .bind(None::<Uuid>)
        .fetch_all(&mut *tx)
        .await?;
    let sessions:Vec<Value>=sqlx::query_scalar(
        "SELECT jsonb_build_object('id',s.id,'name',s.summary->>'name',
            'tracks',ARRAY(SELECT a.track FROM audio_tracks a WHERE (a.workspace_id,a.campaign_id,a.session_id)=($1,$2,s.id) ORDER BY a.track))
         FROM sessions s WHERE workspace_id=$1 AND campaign_id=$2 AND NOT deleted ORDER BY updated DESC,id")
        .bind(wid).bind(cid).fetch_all(&mut *tx).await?;
    if sessions.is_empty() {
        sqlx::query("SELECT 1 FROM campaigns WHERE workspace_id=$1 AND id=$2")
            .bind(wid)
            .bind(cid)
            .fetch_one(&mut *tx)
            .await?;
    }
    // Preview only material the caller authored. Do not expose another
    // writer's pages, recipient lists, titles, secret blocks or citations.
    // Aggregate once per campaign, independently of the size of the roster.
    // Do not send IDs for expired guests or former recipients who are
    // outside the current campaign access list.
    let eligible: Vec<Uuid> = members
        .iter()
        .filter_map(|m| m["user_id"].as_str()?.parse().ok())
        .collect();
    let writing:Value=sqlx::query_scalar(
        "WITH own AS (
             SELECT visibility,recipients FROM materials
             WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3),
          counts AS (
             SELECT recipient,count(*) AS total FROM own,unnest(recipients) recipient
             WHERE visibility='selected' AND recipient=ANY($4::uuid[]) GROUP BY recipient)
         SELECT jsonb_build_object('total',count(*),
             'campaign',count(*) FILTER (WHERE visibility='campaign'),
             'gm',count(*) FILTER (WHERE visibility='gm'),
             'selected',coalesce((SELECT jsonb_object_agg(recipient,total) FROM counts),'{}'::jsonb))
         FROM own")
         .bind(wid).bind(cid).bind(user.id).bind(eligible).fetch_one(&mut *tx).await?;
    Ok(Json(
        json!({"members":members,"sessions":sessions,"writing":writing}),
    ))
}

pub(super) async fn change(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, target)): Path<(Uuid, Uuid, Uuid)>,
    Json(update): Json<Update>,
) -> ApiResult<StatusCode> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    sqlx::query("SELECT id FROM workspaces WHERE id=$1 FOR UPDATE")
        .bind(wid)
        .fetch_one(&mut *tx)
        .await?;
    check_owner(&user.lock_workspace(&mut tx, wid).await?, cid)?;
    let member: Value = sqlx::query_scalar(MEMBERS)
        .bind(wid)
        .bind(cid)
        .bind(target)
        .fetch_one(&mut *tx)
        .await?;
    if member["role"] != update.role || member["policy"]["revision"] != json!(update.revision) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Access changed. Reopen campaign access.",
        ));
    }
    if !member["guest_until"].is_null()
        && (update.audio || update.copy || update.edit || update.publish)
    {
        return Err(DENIED);
    }
    if update.publish
        && !(matches!(update.role.as_str(), "editor" | "gm")
            && update.transcript
            && update.edit
            && update.copy)
        || update.tracks.as_ref().is_some_and(|list| {
            list.len() > 512 || list.iter().any(|name| !media::valid_track(name))
        })
    {
        return Err(INVALID);
    }
    let matching:i64=sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM sessions WHERE workspace_id=$1 AND campaign_id=$2 AND NOT deleted AND id=ANY($3))
         FROM campaigns WHERE workspace_id=$1 AND id=$2")
        .bind(wid).bind(cid).bind(&update.sessions).fetch_one(&mut *tx).await?;
    if update
        .sessions
        .as_ref()
        .is_some_and(|list| list.len() != matching as usize)
    {
        return Err(INVALID);
    }
    sqlx::query("INSERT INTO campaign_access(workspace_id,campaign_id,user_id,revision,sessions,tracks,transcript,audio,copy,edit,publish)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
            ON CONFLICT (workspace_id,campaign_id,user_id) DO UPDATE SET
            revision=$4,sessions=$5,tracks=$6,transcript=$7,audio=$8,copy=$9,edit=$10,publish=$11")
        .bind(wid).bind(cid).bind(target).bind(Uuid::new_v4()).bind(update.sessions).bind(update.tracks)
        .bind(update.transcript).bind(update.audio).bind(update.copy).bind(update.edit).bind(update.publish)
        .execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE inference_jobs SET status='cancelled',lease=NULL,prompt=NULL,phase=NULL
        WHERE workspace_id=$1 AND campaign_id=$2 AND requester=$3 AND status IN ('running','queued')
        AND NOT pwq_job_access($1,$2,$3,session_id,track)",
    )
    .bind(wid)
    .bind(cid)
    .bind(target)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM streams s USING devices d WHERE s.device=d.id AND d.user_id=$1 AND s.path LIKE $2")
        .bind(target).bind(format!("/api/v1/workspaces/{wid}/sessions/{cid}/%")).execute(&mut *tx).await?;
    admin::audit(
        &mut tx,
        wid,
        user.id,
        "Changed campaign access",
        Some(target),
        None,
        None,
    )
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
