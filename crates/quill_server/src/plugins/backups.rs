//! Account snapshots use the writer's current grants. Only immutable gzip objects
//! cross the provider boundary. No transaction stays open across storage calls.
use super::*;
use auth::Tx;
use codec::{Body, Document, Snapshot};
use std::collections::HashSet;
mod codec;
mod jobs;
mod publish;

pub(super) use jobs::run;

const CONFLICT: ApiError = ApiError(
    StatusCode::CONFLICT,
    "Snapshot changed. Reopen the preview.",
);
static CAPACITY: Semaphore = Semaphore::const_new(2);

fn provider() -> ApiResult<&'static Plugin> {
    all().iter().find(|p| p.backups).ok_or(MISSING)
}

pub(super) async fn configure(tx: &mut Tx, plugin: Option<&Plugin>) -> Result<(), sqlx::Error> {
    if let Some(p) = plugin {
        // The registry transaction is serialised across replicas. Coordinate initial
        // enumeration with concurrent writes, then rely on the material trigger.
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM pwq_backups.activation WHERE provider=$1)",
        )
        .bind(&p.id)
        .fetch_one(&mut **tx)
        .await?
        {
            sqlx::query("LOCK TABLE materials IN SHARE ROW EXCLUSIVE MODE")
                .execute(&mut **tx)
                .await?;
            sqlx::query(
                "INSERT INTO pwq_backups.activation(provider) VALUES ($1)
                ON CONFLICT(singleton) DO UPDATE SET provider=excluded.provider",
            )
            .bind(&p.id)
            .execute(&mut **tx)
            .await?;
            sqlx::query("INSERT INTO pwq_backups.backup_work(author,workspace_id,campaign_id,due)
                SELECT DISTINCT author,workspace_id,campaign_id,now() FROM materials ON CONFLICT DO NOTHING")
                .execute(&mut **tx).await?;
        }
    } else {
        sqlx::query("DELETE FROM pwq_backups.activation")
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
struct Scope {
    payer: Uuid,
    workspace: Uuid,
    campaign: Uuid,
}

#[derive(PartialEq)]
struct Meta {
    scope: Scope,
    digest: String,
    size: usize,
}

async fn begin(pool: &PgPool, p: &Plugin, user: Option<&User>) -> ApiResult<Tx> {
    let mut tx = if let Some(user) = user {
        user.account()?;
        let mut tx = user.begin(pool).await?;
        if !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM devices
            WHERE id=$1 AND user_id=$2 AND is_login AND approved_by IS NULL AND NOT browser_qr)",
        )
        .bind(user.device)
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?
        {
            return Err(UNAUTH);
        }
        tx
    } else {
        pool.begin().await?
    };
    sqlx::query(
        "SELECT i.id FROM pwq_plugins.installed i JOIN pwq_backups.activation a ON a.provider=i.id
      WHERE i.id=$1 AND i.version=$2 AND i.enabled AND NOT i.paused FOR SHARE",
    )
    .bind(&p.id)
    .bind(&p.version)
    .fetch_one(&mut *tx)
    .await?;
    Ok(tx)
}

impl Scope {
    async fn access(self, tx: &mut Tx, writing: bool) -> ApiResult<bool> {
        let Self {
            payer,
            workspace,
            campaign,
        } = self;
        let rights = auth::Membership::lock(tx, workspace, payer).await?;
        let role = rights.check(campaign, false)?;
        let edit=sqlx::query_scalar::<_,bool>("SELECT coalesce(a.edit,true) FROM campaigns c
           JOIN memberships m ON m.workspace_id=c.workspace_id AND m.user_id=$3
           LEFT JOIN campaign_access a ON (a.workspace_id,a.campaign_id,a.user_id)=(c.workspace_id,c.id,m.user_id)
           WHERE c.workspace_id=$1 AND c.id=$2 AND m.guest_until IS NULL AND coalesce(a.copy,true) FOR SHARE OF c")
           .bind(workspace).bind(campaign).bind(payer).fetch_optional(&mut **tx).await?.ok_or(DENIED)?;
        if writing && (role == "viewer" || !edit) {
            return Err(DENIED);
        }
        Ok(matches!(role, "owner" | "editor"))
    }
}

async fn inventory(State(state): State<AppState>, user: User) -> ApiResult<Json<Value>> {
    let mut tx = begin(&state.pool, provider()?, Some(&user)).await?;
    let list: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',id,'workspace',workspace,
        'campaign',campaign,'size',size,'created',created) FROM pwq_backups.objects
        WHERE payer=$1 AND ready AND kind='backup' ORDER BY created DESC LIMIT 500",
    )
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Json(Value::Array(list)))
}

async fn remove(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let p = provider()?;
    let mut tx = begin(&state.pool, p, Some(&user)).await?;
    sqlx::query(
        "UPDATE pwq_backups.objects SET ready=false
        WHERE payer=$1 AND id=$2 AND ready AND kind='backup' RETURNING id",
    )
    .bind(user.id)
    .bind(key)
    .fetch_one(&mut *tx)
    .await?;
    jobs::retire(&mut tx, user.id, key).await?;
    tx.commit().await?;
    jobs::purge(&state.pool, p, user.id, key).await?;
    Ok(Json(json!({})))
}

async fn metadata(
    pool: &PgPool,
    p: &Plugin,
    user: &User,
    key: Uuid,
    writing: bool,
) -> ApiResult<(Tx, Meta, bool)> {
    let mut tx = begin(pool, p, Some(user)).await?;
    let (workspace, campaign) = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT workspace,campaign FROM pwq_backups.objects
        WHERE id=$1 AND payer=$2 AND kind='backup' AND ready",
    )
    .bind(key)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    let scope = Scope {
        payer: user.id,
        workspace,
        campaign,
    };
    let editor = scope.access(&mut tx, writing).await?;
    let (digest,size)=sqlx::query_as::<_,(String,i64)>("SELECT digest,size FROM pwq_backups.objects
        WHERE id=$1 AND payer=$2 AND workspace=$3 AND campaign=$4 AND kind='backup' AND ready FOR UPDATE")
        .bind(key).bind(user.id).bind(workspace).bind(campaign).fetch_one(&mut *tx).await?;
    let size = usize::try_from(size)
        .ok()
        .filter(|s| *s <= codec::MAX_OBJECT)
        .ok_or(codec::LARGE)?;
    Ok((
        tx,
        Meta {
            scope,
            digest,
            size,
        },
        editor,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    digest: String,
    documents: Vec<Uuid>,
    confirm: bool,
}

enum Read {
    Download,
    Preview,
    Restore(Selection),
}

async fn read(pool: &PgPool, user: &User, key: Uuid, action: Read) -> ApiResult<Response> {
    let p = provider()?;
    let writing = !matches!(action, Read::Download);
    let _slot = CAPACITY.try_acquire().map_err(|_| UNAVAILABLE)?;
    let (tx, meta, _) = metadata(pool, p, user, key, writing).await?;
    tx.commit().await?;
    let data = objects::get(p, user.id, key, meta.size).await?;
    let (saved, bytes, docs) = tokio::task::spawn_blocking(move || {
        let docs = codec::decode(&meta, &data)?;
        Ok::<_, ApiError>((meta, data, docs))
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    let (mut tx, meta, editor) = metadata(pool, p, user, key, writing).await?;
    if saved != meta {
        return Err(CONFLICT);
    }
    let scope = meta.scope;
    let response = match action {
        Read::Download => (
            [
                (header::CONTENT_TYPE, "application/gzip".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"pwq-{key}.json.gz\""),
                ),
                (header::CACHE_CONTROL, "private, no-store".to_string()),
            ],
            bytes,
        )
            .into_response(),
        Read::Preview => {
            let documents:Vec<_>=docs.iter().map(|d|json!({"id":d.id,"kind":d.kind,"title":d.body.title,"eligible":d.kind!="handout" || editor})).collect();
            Json(
                json!({"digest":meta.digest,"workspace":scope.workspace,"campaign":scope.campaign,
                  "visibility":"private","documents":documents}),
            )
            .into_response()
        }
        Read::Restore(selection) => {
            if selection.digest != meta.digest {
                return Err(CONFLICT);
            }
            let mut copies = Vec::new();
            let mut changed = false;
            for source in selection.documents {
                let doc = docs.iter().find(|d| d.id == source).ok_or(INVALID)?;
                if doc.kind == "handout" && !editor {
                    return Err(DENIED);
                }
                let existing: Option<Uuid> = sqlx::query_scalar(
                    "SELECT restored FROM pwq_backups.restore_receipts
                    WHERE snapshot=$1 AND document=$2",
                )
                .bind(key)
                .bind(source)
                .fetch_optional(&mut *tx)
                .await?;
                let id = if let Some(id) = existing {
                    id
                } else {
                    let id = Uuid::new_v4();
                    changed = true;
                    let mut body = json!(doc.body);
                    if doc.kind == "knowledge" {
                        body["status"] = json!("unverified")
                    }
                    sqlx::query(
                        "INSERT INTO materials(workspace_id,campaign_id,id,author,kind,
                        body,visibility,recipients,version,allow_clone,inherit_access)
                        VALUES($1,$2,$3,$4,$5,$6,'private','{}',1,false,false)",
                    )
                    .bind(scope.workspace)
                    .bind(scope.campaign)
                    .bind(id)
                    .bind(user.id)
                    .bind(&doc.kind)
                    .bind(body)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query("INSERT INTO pwq_backups.restore_receipts(snapshot,document,workspace,campaign,restored)
                        VALUES($1,$2,$3,$4,$5)")
                        .bind(key).bind(source).bind(scope.workspace).bind(scope.campaign).bind(id)
                        .execute(&mut *tx).await?;
                    id
                };
                copies.push(json!({"source":source,"id":id,"created":existing.is_none()}));
            }
            if changed {
                crate::changes::workspace(&mut tx, scope.workspace).await?;
            }
            Json(json!({"copies":copies})).into_response()
        }
    };
    tx.commit().await?;
    Ok(response)
}

async fn preview(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Uuid>,
) -> ApiResult<Response> {
    read(&state.pool, &user, key, Read::Preview).await
}
async fn download(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Uuid>,
) -> ApiResult<Response> {
    read(&state.pool, &user, key, Read::Download).await
}
async fn restore(
    State(state): State<AppState>,
    user: User,
    Path(key): Path<Uuid>,
    Json(selection): Json<Selection>,
) -> ApiResult<Response> {
    if !selection.confirm
        || selection.digest.len() != 64
        || !selection.digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=100).contains(&selection.documents.len())
        || selection.documents.iter().collect::<HashSet<_>>().len() != selection.documents.len()
    {
        return Err(INVALID);
    }
    read(&state.pool, &user, key, Read::Restore(selection)).await
}

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/cloud/backups", get(inventory))
        .route("/cloud/backups/{key}", get(download).delete(remove))
        .route("/cloud/backups/{key}/preview", get(preview))
        .route("/cloud/backups/{key}/restore", post(restore))
        .route(
            "/cloud/backups/{workspace}/{campaign}",
            post(publish::create),
        )
}
