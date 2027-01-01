//! Personal and workspace Knowledge. The campaign leaf is a regular material,
//! so every reader, image, review and discussion uses the same audience.
use super::*;
use auth::Tx;
use axum::extract::Query;
use serde::Deserialize;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/collections",
            get(list)
                .post(change)
                .layer(DefaultBodyLimit::max(5 * 1024 * 1024)),
        )
        .route("/collections/defaults", get(current))
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct Scope {
    workspace: Option<Uuid>,
    campaign: Option<Uuid>,
}

const STALE: ApiError = ApiError(
    StatusCode::CONFLICT,
    "Document or permissions changed. Refresh and try again.",
);

impl Scope {
    async fn authorise(self, tx: &mut Tx, user: &User, write: bool) -> ApiResult<String> {
        let Some(w) = self.workspace else {
            return if self.campaign.is_none() {
                Ok("personal".into())
            } else {
                Err(INVALID)
            };
        };
        let membership = user.lock_workspace(tx, w).await?;
        if let Some(c) = self.campaign {
            let role = membership.check(c, false)?;
            if write && role == "viewer" {
                return Err(DENIED);
            }
            sqlx::query("SELECT id FROM campaigns WHERE workspace_id=$1 AND id=$2 FOR SHARE")
                .bind(w)
                .bind(c)
                .fetch_one(&mut **tx)
                .await?;
            Ok(role.to_owned())
        } else {
            // Campaign-only invitations never reveal the broader library.
            let access: bool = sqlx::query_scalar(
                "SELECT library_access FROM memberships WHERE workspace_id=$1 AND user_id=$2",
            )
            .bind(w)
            .bind(user.id)
            .fetch_one(&mut **tx)
            .await?;
            if !access || (write && membership.role == "viewer") {
                return Err(DENIED);
            }
            Ok(membership.role)
        }
    }
}

// Serialise a writer's default edits and promotions across all replicas.
// Take this lock after scope checks and before locking individual pages.
pub(super) async fn lock(tx: &mut Tx, author: Uuid) -> ApiResult<i64> {
    sqlx::query("INSERT INTO document_epochs(author) VALUES($1) ON CONFLICT DO NOTHING")
        .bind(author)
        .execute(&mut **tx)
        .await?;
    Ok(
        sqlx::query_scalar("SELECT version FROM document_epochs WHERE author=$1 FOR UPDATE")
            .bind(author)
            .fetch_one(&mut **tx)
            .await?,
    )
}

async fn policy(tx: &mut Tx, author: Uuid, s: Scope) -> ApiResult<(bool, bool, bool)> {
    Ok(sqlx::query_as("SELECT * FROM document_policy($1,$2,$3)")
        .bind(author)
        .bind(s.workspace)
        .bind(s.campaign)
        .fetch_one(&mut **tx)
        .await?)
}

fn audience(shared: bool) -> &'static str {
    if shared { "members" } else { "private" }
}
fn visibility(shared: bool) -> &'static str {
    if shared { "campaign" } else { "private" }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetPolicy {
    workspace: Option<Uuid>,
    campaign: Option<Uuid>,
    origin: Option<Uuid>,
}

async fn current(
    State(state): State<AppState>,
    user: User,
    Query(target): Query<TargetPolicy>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let s = Scope {
        workspace: target.workspace,
        campaign: target.campaign,
    };
    let mut tx = user.begin(&state.pool).await?;
    s.authorise(&mut tx, &user, false).await?;
    let (shared,clone,inherited,epoch):(bool,bool,bool,i64)=sqlx::query_as("SELECT shared,allow_clone,inherited,coalesce((SELECT version FROM document_epochs WHERE author=$1),0) FROM document_policy($1,$2,$3)")
      .bind(user.id).bind(s.workspace).bind(s.campaign).fetch_one(&mut *tx).await?;
    let mut result = json!({"visibility":visibility(shared),"clone":clone,"version":epoch,"inherited":inherited});
    // A preview may count only the caller's own prior promotions. Never reveal
    // another author's copies or move document text across scopes.
    if let (Some(origin), Some(workspace)) = (target.origin, s.workspace) {
        let duplicates: i64 = if let Some(campaign) = s.campaign {
            sqlx::query_scalar("SELECT count(*) FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND author=$3 AND origin=$4")
                .bind(workspace).bind(campaign).bind(user.id).bind(origin).fetch_one(&mut *tx).await?
        } else {
            sqlx::query_scalar("SELECT count(*) FROM knowledge_pages WHERE workspace_id=$1 AND author=$2 AND origin=$3")
                .bind(workspace).bind(user.id).bind(origin).fetch_one(&mut *tx).await?
        };
        result["promotions"] = json!(duplicates);
    }
    Ok(Json(result))
}

pub(super) async fn check_new(
    tx: &mut Tx,
    uid: Uuid,
    wid: Uuid,
    cid: Uuid,
    epoch: i64,
    audience: &str,
) -> ApiResult<bool> {
    if lock(tx, uid).await? != epoch {
        return Err(STALE);
    }
    let (shared, clone, _) = policy(
        tx,
        uid,
        Scope {
            workspace: Some(wid),
            campaign: Some(cid),
        },
    )
    .await?;
    if visibility(shared) != audience {
        return Err(STALE);
    }
    Ok(clone)
}

async fn list(
    State(state): State<AppState>,
    user: User,
    Query(s): Query<Scope>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let role = s.authorise(&mut tx, &user, false).await?;
    let epoch: i64 = sqlx::query_scalar(
        "SELECT coalesce((SELECT version FROM document_epochs WHERE author=$1),0)",
    )
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    let (shared, clone, inherited) = policy(&mut tx, user.id, s).await?;
    let pages: Vec<Value> = if let Some(c) = s.campaign {
        sqlx::query_scalar("SELECT jsonb_strip_nulls(jsonb_build_object('id',id,'version',version,'own',author=$3,
            'kind',kind,'title',body->>'title','text',body->>'text','category',body->>'category',
            'access',CASE WHEN visibility='campaign' THEN 'members' ELSE visibility END,
            'clone',allow_clone,'inherited',inherit_access,
            'source',CASE WHEN origin IS NOT NULL AND author=$3 THEN jsonb_build_object('id',origin,'version',origin_version) END))
            FROM materials WHERE workspace_id=$1 AND campaign_id=$2 AND (author=$3 OR visibility='campaign'
            OR (visibility='gm' AND $4='owner') OR (visibility='selected' AND $3=ANY(recipients))) ORDER BY lower(body->>'title'),id")
            .bind(s.workspace).bind(c).bind(user.id).bind(role).fetch_all(&mut *tx).await?
    } else {
        sqlx::query_scalar("SELECT jsonb_strip_nulls(jsonb_build_object('id',id,'version',version,'own',author=$2,
            'kind','knowledge','title',title,'text',body,'category',category,'access',CASE WHEN shared THEN 'members' ELSE 'private' END,
            'clone',allow_clone,'inherited',inherit_access,
            'source',CASE WHEN origin IS NOT NULL AND author=$2 THEN jsonb_build_object('id',origin,'version',origin_version) END))
            FROM knowledge_pages WHERE workspace_id IS NOT DISTINCT FROM $1 AND (author=$2 OR shared) ORDER BY lower(title),id")
            .bind(s.workspace).bind(user.id).fetch_all(&mut *tx).await?
    };
    Ok(Json(
        json!({"defaults":{"access":audience(shared),"clone":clone,"version":epoch,"inherited":inherited},"pages":pages}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    policy_epoch: Option<i64>,
    action: String,
    workspace: Option<Uuid>,
    campaign: Option<Uuid>,
    base: i64,
    id: Option<Uuid>,
    target: Option<Uuid>,
    title: Option<String>,
    text: Option<String>,
    category: Option<String>,
    inherited: Option<bool>,
    access: Option<String>,
    clone: Option<bool>,
}

impl Edit {
    fn scope(&self) -> Scope {
        Scope {
            workspace: self.workspace,
            campaign: self.campaign,
        }
    }
    fn explicit(&self) -> ApiResult<(bool, bool)> {
        let shared = match self.access.as_deref() {
            Some("private") => false,
            Some("members") => true,
            _ => return Err(INVALID),
        };
        Ok((shared, self.clone.ok_or(INVALID)?))
    }
    fn content(&self) -> ApiResult<(&str, &str, &str)> {
        let title = self.title.as_deref().ok_or(INVALID)?.trim();
        let text = self.text.as_deref().ok_or(INVALID)?;
        let category = self.category.as_deref().unwrap_or("Lore");
        if title.is_empty()
            || title.len() > 240
            || text.trim().is_empty()
            || text.len() > 1_048_576
            || !matches!(
                category,
                "Session"
                    | "Character"
                    | "Monster"
                    | "Location"
                    | "Faction"
                    | "Item"
                    | "Quest"
                    | "Event"
                    | "Lore"
            )
        {
            return Err(INVALID);
        }
        Ok((title, text, category))
    }
}

async fn defaults(tx: &mut Tx, author: Uuid, e: &Edit, epoch: i64) -> ApiResult<()> {
    if e.base != epoch {
        return Err(STALE);
    }
    if e.inherited.ok_or(INVALID)? {
        if e.workspace.is_none() {
            return Err(INVALID);
        }
        sqlx::query("DELETE FROM document_defaults WHERE author=$1 AND workspace_id IS NOT DISTINCT FROM $2 AND campaign_id IS NOT DISTINCT FROM $3")
            .bind(author).bind(e.workspace).bind(e.campaign).execute(&mut **tx).await?;
    } else {
        let (shared, clone) = e.explicit()?;
        sqlx::query("INSERT INTO document_defaults VALUES($1,$2,$3,$4,$5)
            ON CONFLICT(author,workspace_id,campaign_id) DO UPDATE SET shared=excluded.shared,allow_clone=excluded.allow_clone")
            .bind(author).bind(e.workspace).bind(e.campaign).bind(shared).bind(clone).execute(&mut **tx).await?;
    }
    sqlx::query("UPDATE document_epochs SET version=version+1 WHERE author=$1")
        .bind(author)
        .execute(&mut **tx)
        .await?;
    // Materialise effective policy in the same transaction. Existing audience
    // triggers clear discussions when readers change and expire stale reviews.
    let touched: Vec<Uuid> = sqlx::query_scalar(include_str!("inherit.sql"))
        .bind(author)
        .bind(e.workspace)
        .bind(e.campaign)
        .fetch_all(&mut **tx)
        .await?;
    for w in touched {
        changes::workspace(tx, w).await?;
    }
    Ok(())
}

async fn permissions(tx: &mut Tx, author: Uuid, e: &Edit) -> ApiResult<(Uuid, i64)> {
    let id = e.id.ok_or(INVALID)?;
    let inherit = e.inherited.ok_or(INVALID)?;
    // Notebook selects individual recipients and GM-only audiences. A
    // cloning-only change here must never replace or broaden that selection.
    if let (Some(c), Some(access @ ("selected" | "gm"))) = (e.campaign, e.access.as_deref())
        && !inherit
    {
        let version = sqlx::query_scalar(
            "UPDATE materials SET inherit_access=false,
             allow_clone=$6,version=version+1 WHERE workspace_id=$1 AND campaign_id=$2
             AND id=$3 AND author=$4 AND version=$5 AND visibility=$7 RETURNING version",
        )
        .bind(e.workspace)
        .bind(c)
        .bind(id)
        .bind(author)
        .bind(e.base)
        .bind(e.clone.ok_or(INVALID)?)
        .bind(access)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(STALE)?;
        return Ok((id, version));
    }
    let (shared, clone) = if inherit {
        let (s, c, _) = policy(tx, author, e.scope()).await?;
        (s, c)
    } else {
        e.explicit()?
    };
    let version: Option<i64> = if let Some(c) = e.campaign {
        sqlx::query_scalar("UPDATE materials SET inherit_access=$6,visibility=$7,allow_clone=$8,
            recipients='{}',version=version+1 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND author=$4 AND version=$5
            RETURNING version")
            .bind(e.workspace).bind(c).bind(id).bind(author).bind(e.base).bind(inherit)
            .bind(visibility(shared)).bind(clone).fetch_optional(&mut **tx).await?
    } else {
        sqlx::query_scalar("UPDATE knowledge_pages SET inherit_access=$5,shared=$6,allow_clone=$7,version=version+1
            WHERE workspace_id IS NOT DISTINCT FROM $1 AND id=$2 AND author=$3 AND version=$4 RETURNING version")
            .bind(e.workspace).bind(id).bind(author).bind(e.base).bind(inherit)
            .bind(shared && e.workspace.is_some()).bind(clone).fetch_optional(&mut **tx).await?
    };
    Ok((id, version.ok_or(STALE)?))
}

async fn write(tx: &mut Tx, author: Uuid, e: &Edit) -> ApiResult<(Uuid, i64)> {
    if e.campaign.is_some() {
        return Err(INVALID);
    }
    let (title, text, category) = e.content()?;
    if let Some(id) = e.id {
        return sqlx::query_as("UPDATE knowledge_pages SET title=$5,body=$6,category=$7,version=version+1
           WHERE id=$1 AND workspace_id IS NOT DISTINCT FROM $2 AND author=$3 AND version=$4 RETURNING id,version")
           .bind(id).bind(e.workspace).bind(author).bind(e.base).bind(title).bind(text).bind(category)
           .fetch_optional(&mut **tx).await?.ok_or(STALE);
    }
    if e.base != 0 {
        return Err(INVALID);
    }
    let (shared, clone, _) = policy(tx, author, e.scope()).await?;
    Ok(sqlx::query_as(
        "INSERT INTO knowledge_pages(author,workspace_id,title,body,category,shared,allow_clone)
        VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id,version",
    )
    .bind(author)
    .bind(e.workspace)
    .bind(title)
    .bind(text)
    .bind(category)
    .bind(shared && e.workspace.is_some())
    .bind(clone)
    .fetch_one(&mut **tx)
    .await?)
}

// Promotion copies a reviewed public body forward exactly one tier. No
// client-supplied source text, recipients, secret blocks or private identifiers.
async fn promote(tx: &mut Tx, author: Uuid, e: &Edit, target: Scope) -> ApiResult<(Uuid, i64)> {
    let source = e.id.ok_or(INVALID)?;
    let (title, text, category): (String, String, String) = sqlx::query_as(
        "SELECT title,body,category FROM knowledge_pages WHERE author=$1 AND id=$2 AND version=$3
         AND workspace_id IS NOT DISTINCT FROM $4 FOR SHARE",
    )
    .bind(author)
    .bind(source)
    .bind(e.base)
    .bind(e.workspace)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(STALE)?;
    let (shared, clone, _) = policy(tx, author, target).await?;
    let dest = target.workspace.ok_or(INVALID)?;
    if let Some(c) = target.campaign {
        let body = json!({"title":title,"text":text,"category":category,"status":"unverified"});
        Ok(sqlx::query_as("INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,
          recipients,body,version,inherit_access,allow_clone,origin,origin_version)
          VALUES($1,$2,gen_random_uuid(),$3,'knowledge',$4,'{}',$5,1,true,$6,$7,$8) RETURNING id,version")
          .bind(dest).bind(c).bind(author).bind(visibility(shared)).bind(body).bind(clone).bind(source).bind(e.base)
          .fetch_one(&mut **tx).await?)
    } else {
        Ok(sqlx::query_as("INSERT INTO knowledge_pages(author,workspace_id,title,body,category,shared,allow_clone,origin,origin_version)
           VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id,version")
           .bind(author).bind(dest).bind(title).bind(text).bind(category).bind(shared)
           .bind(clone).bind(source).bind(e.base).fetch_one(&mut **tx).await?)
    }
}

// Detached copies are always private and opt out of future inheritance.
// This path deliberately copies only public writing, never embedded images.
async fn transferable(
    tx: &mut Tx,
    user: Uuid,
    e: &Edit,
    role: &str,
) -> ApiResult<(String, String, String)> {
    let id = e.id.ok_or(INVALID)?;
    let (title, text, category): (String, String, String) = if let Some(c) = e.campaign {
        let w = e.workspace.ok_or(INVALID)?;
        let grant = auth::access::Policy::load(tx, w, c, user).await?;
        if !grant.copy {
            return Err(DENIED);
        }
        sqlx::query_as(
            "SELECT body->>'title',body->>'text',coalesce(body->>'category','Lore') FROM materials
            WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 AND version=$4 AND allow_clone
            AND (author=$5 OR visibility='campaign' OR (visibility='gm' AND $6='owner') OR
            (visibility='selected' AND $5=ANY(recipients))) FOR SHARE",
        )
        .bind(w)
        .bind(c)
        .bind(id)
        .bind(e.base)
        .bind(user)
        .bind(role)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(MISSING)?
    } else {
        sqlx::query_as("SELECT title,body,category FROM knowledge_pages WHERE workspace_id IS NOT DISTINCT FROM $1
            AND id=$2 AND version=$3 AND allow_clone AND (author=$4 OR shared) FOR SHARE")
            .bind(e.workspace).bind(id).bind(e.base).bind(user).fetch_optional(&mut **tx).await?.ok_or(MISSING)?
    };
    let text = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("![[image:"))
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return Err(INVALID);
    }
    Ok((title, text, category))
}

async fn clone_page(tx: &mut Tx, user: Uuid, e: &Edit, role: &str) -> ApiResult<(Uuid, i64)> {
    let (title, text, category) = transferable(tx, user, e, role).await?;
    Ok(sqlx::query_as(
        "INSERT INTO knowledge_pages(author,title,body,category,inherit_access)
         VALUES($1,$2,$3,$4,false) RETURNING id,version",
    )
    .bind(user)
    .bind(title)
    .bind(text)
    .bind(category)
    .fetch_one(&mut **tx)
    .await?)
}

async fn change(
    State(state): State<AppState>,
    user: User,
    Json(e): Json<Edit>,
) -> ApiResult<Json<Value>> {
    user.account()?;
    let mut tx = user.begin(&state.pool).await?;
    let role = e
        .scope()
        .authorise(
            &mut tx,
            &user,
            !matches!(e.action.as_str(), "clone" | "export"),
        )
        .await?;
    // A download is a read. Lock the reviewed version through the final
    // authorisation check but never notify watchers or create a local copy.
    if e.action == "export" && e.target.is_none() {
        let (title, text, category) = transferable(&mut tx, user.id, &e, &role).await?;
        tx.commit().await?;
        return Ok(Json(json!({"title":title,"text":text,"category":category})));
    }
    let mut dest = e.scope();
    if e.action == "promote" {
        let target = e.target.ok_or(INVALID)?;
        if e.campaign.is_some() {
            return Err(INVALID);
        }
        dest = if e.workspace.is_some() {
            Scope {
                workspace: e.workspace,
                campaign: Some(target),
            }
        } else {
            Scope {
                workspace: Some(target),
                campaign: None,
            }
        };
        dest.authorise(&mut tx, &user, true).await?;
    } else if e.target.is_some() {
        return Err(INVALID);
    }
    let epoch = lock(&mut tx, user.id).await?;
    if (matches!(e.action.as_str(), "promote" | "permissions")
        || (e.action == "write" && e.id.is_none()))
        && e.policy_epoch != Some(epoch)
    {
        return Err(STALE);
    }
    let result = match e.action.as_str() {
        "delete" if e.campaign.is_none() => {
            let id = e.id.ok_or(INVALID)?;
            sqlx::query("DELETE FROM knowledge_pages WHERE author=$1 AND id=$2 AND version=$3 AND workspace_id IS NOT DISTINCT FROM $4 RETURNING id")
                .bind(user.id).bind(id).bind(e.base).bind(e.workspace).fetch_optional(&mut *tx).await?.ok_or(STALE)?;
            json!({"id":id,"version":e.base})
        }
        "defaults" => {
            defaults(&mut tx, user.id, &e, epoch).await?;
            json!({"version":epoch+1})
        }
        "write" | "permissions" | "promote" | "clone" => {
            let (id, version) = match e.action.as_str() {
                "write" => write(&mut tx, user.id, &e).await?,
                "permissions" => permissions(&mut tx, user.id, &e).await?,
                "promote" => promote(&mut tx, user.id, &e, dest).await?,
                _ => clone_page(&mut tx, user.id, &e, &role).await?,
            };
            json!({"id":id,"version":version})
        }
        _ => return Err(INVALID),
    };
    if let Some(w) = dest.workspace.filter(|_| e.action != "clone") {
        changes::workspace(&mut tx, w).await?
    }
    changes::account(&mut tx, user.id).await?;
    tx.commit().await?;
    Ok(Json(result))
}
