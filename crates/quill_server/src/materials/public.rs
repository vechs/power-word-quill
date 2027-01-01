//! Explicit, revision-bound text sharing by the current GM author. Anonymous
//! readers receive no account session and cannot enumerate other documents.
use super::*;
use axum::routing::{delete, post};

type Key = (Uuid, Uuid, Uuid);

pub(crate) fn configured() -> Result<bool, &'static str> {
    match env::var("PWQ_PUBLIC_HANDOUTS").as_deref() {
        Ok("true" | "1") => Ok(true),
        Err(env::VarError::NotPresent) | Ok("false" | "0") => Ok(false),
        _ => Err("Set PWQ_PUBLIC_HANDOUTS to true or false"),
    }
}

pub(crate) fn routes(enabled: bool) -> Result<Router<AppState>, &'static str> {
    let root = "/api/v1/workspaces/{wid}/campaigns/{cid}/materials/{id}/public-link";
    let mut routes = Router::new()
        .route(root, get(status).post(issue))
        .route(&format!("{root}/{{link}}"), delete(revoke));
    if enabled {
        let reader = Router::new().route("/api/v1/public/handout", post(read));
        routes = routes
            .merge(security::limit(reader, 250, 40)?)
            .route(
                "/handout",
                get(|| async { Html(include_str!("../../web/handout.html")) }),
            )
            .route(
                "/handout.js",
                get(|| async {
                    (
                        [(header::CONTENT_TYPE, "text/javascript")],
                        include_str!("../../web/handout.js"),
                    )
                }),
            );
    }
    Ok(routes.layer(DefaultBodyLimit::max(1024)))
}

async fn author(
    state: &AppState,
    user: &User,
    (w, c, id): Key,
) -> ApiResult<(auth::Tx, i64, bool)> {
    user.account()?;
    let (mut tx, role) = allowed(state, user, w, c).await?;
    if role != "owner" {
        return Err(DENIED);
    }
    let policy = auth::access::Policy::load(&mut tx, w, c, user.id).await?;
    // The material lock serialises issuance, explicit revocation and revision
    // changes. Never widen an audience or turn cloning on as a side effect.
    let (version, eligible): (i64, bool) = sqlx::query_as(
        "SELECT version,visibility='campaign' AND allow_clone FROM materials
         WHERE (workspace_id,campaign_id,id,author)=($1,$2,$3,$4) AND kind='handout'
         FOR NO KEY UPDATE",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    Ok((tx, version, eligible && policy.copy))
}

async fn status(
    State(state): State<AppState>,
    user: User,
    Path(key @ (w, c, id)): Path<Key>,
) -> ApiResult<Json<Value>> {
    let (mut tx, version, eligible) = author(&state, &user, key).await?;
    let mut result = json!({"enabled":state.public_handouts,"eligible":eligible,"version":version,"id":null,"expires":null});
    if let Some(link)=sqlx::query_scalar::<_,Value>(
        "SELECT jsonb_build_object('id',id,'expires',expires) FROM public_handouts
        WHERE (workspace_id,campaign_id,material_id,issuer,version)=($1,$2,$3,$4,$5) AND expires>clock_timestamp()")
        .bind(w).bind(c).bind(id).bind(user.id).bind(version).fetch_optional(&mut *tx).await? {
        result["id"]=link["id"].clone();
        result["expires"]=link["expires"].clone();
    }
    Ok(Json(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    base: i64,
    minutes: i32,
    confirm_public: bool,
}

async fn issue(
    State(state): State<AppState>,
    user: User,
    Path(key @ (w, c, id)): Path<Key>,
    Json(request): Json<Issue>,
) -> ApiResult<Json<Value>> {
    if !state.public_handouts {
        return Err(MISSING);
    }
    if !request.confirm_public || !(1..=10_080).contains(&request.minutes) {
        return Err(INVALID);
    }
    let (mut tx, version, eligible) = author(&state, &user, key).await?;
    if version != request.base {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Handout changed. Review the current version.",
        ));
    }
    if !eligible {
        return Err(DENIED);
    }
    let code = auth::secret();
    let mut result:Value=sqlx::query_scalar(
        "INSERT INTO public_handouts(workspace_id,campaign_id,material_id,issuer,version,id,digest,expires)
         VALUES ($1,$2,$3,$4,$5,$6,$7,clock_timestamp()+$8::integer*interval '1 minute')
         ON CONFLICT(workspace_id,campaign_id,material_id) DO UPDATE SET
             id=excluded.id,digest=excluded.digest,expires=excluded.expires,version=excluded.version,issuer=excluded.issuer
         WHERE public_handouts.expires<=clock_timestamp()
         RETURNING jsonb_build_object('id',id,'expires',expires,'version',version)")
        .bind(w).bind(c).bind(id).bind(user.id).bind(version).bind(Uuid::new_v4())
        .bind(auth::digest(&code)).bind(request.minutes).fetch_optional(&mut *tx).await?
        .ok_or(ApiError(StatusCode::CONFLICT,"Revoke the current link before sharing again."))?;
    auth::admin::audit(
        &mut tx,
        w,
        user.id,
        "Shared public handout",
        None,
        None,
        None,
    )
    .await?;
    changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    result["code"] = json!(code);
    Ok(Json(result))
}

async fn revoke(
    State(state): State<AppState>,
    user: User,
    Path((w, c, id, link)): Path<(Uuid, Uuid, Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let (mut tx, _, _) = author(&state, &user, (w, c, id)).await?;
    sqlx::query("DELETE FROM public_handouts WHERE (workspace_id,campaign_id,material_id,issuer,id)=($1,$2,$3,$4,$5) RETURNING id")
        .bind(w).bind(c).bind(id).bind(user.id).bind(link).fetch_one(&mut *tx).await?;
    auth::admin::audit(
        &mut tx,
        w,
        user.id,
        "Revoked public handout",
        None,
        None,
        None,
    )
    .await?;
    changes::workspace(&mut tx, w).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    code: String,
}

async fn read(State(state): State<AppState>, Json(request): Json<Read>) -> ApiResult<Json<Value>> {
    if request.code.len() != 64 || !request.code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(MISSING);
    }
    let digest = auth::digest(&request.code);
    let mut tx = state.pool.begin().await?;
    // Resolve the opaque locator, acquire normal membership locks, then
    // revalidate the exact grant after any concurrent writer has committed.
    let (w, c, id, u): (Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT workspace_id,campaign_id,material_id,issuer FROM public_handouts
         WHERE digest=$1 AND expires>clock_timestamp()",
    )
    .bind(&digest)
    .fetch_one(&mut *tx)
    .await?;
    let m = auth::Membership::lock(&mut tx, w, u).await?;
    if m.check(c, false)? != "owner" || !auth::access::Policy::load(&mut tx, w, c, u).await?.copy {
        return Err(MISSING);
    }
    let (version, title, text): (i64, String, String) = sqlx::query_as(
        "SELECT version,body->>'title',body->>'text' FROM materials
         WHERE (workspace_id,campaign_id,id,author)=($1,$2,$3,$4)
         AND kind='handout' AND visibility='campaign' AND allow_clone FOR SHARE",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .bind(u)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "SELECT id FROM public_handouts
        WHERE (workspace_id,campaign_id,material_id,issuer,version,digest)=($1,$2,$3,$4,$5,$6)
        AND expires>clock_timestamp() FOR SHARE",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .bind(u)
    .bind(version)
    .bind(digest)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Json(json!({"title":plain(&title),"text":plain(&text)})))
}

// Strip inline references to server image IDs. No Markdown, linked records,
// attachment names or HTML are resolved by the public reader.
fn plain(mut text: &str) -> String {
    let mut out = String::new();
    while let Some((prefix, after)) = text.split_once("![[image:") {
        out.push_str(prefix);
        let Some((_, tail)) = after.split_once("]]") else {
            return out;
        };
        text = tail;
    }
    out.push_str(text);
    out
}
