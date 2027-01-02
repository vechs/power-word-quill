//! Only the GM's signed review may give Foundry a temporary image capability.
//! No remote fetch, user URL or raw upload is ever sent to the connector.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

pub(super) fn origin() -> Option<String> {
    security::public_origin(&env::var("PWQ_PUBLIC_ORIGIN").ok()?).ok()
}

pub(super) async fn limits(tx: &mut auth::Tx, w: Uuid, c: Uuid) -> ApiResult<(usize, usize)> {
    let (monster,item):(i64,i64)=sqlx::query_as("SELECT
        CASE WHEN $3 THEN public.pwq_policy_upload(payer,'monster') ELSE public.pwq_wizard_upload_bytes(payer,'monster') END,
        CASE WHEN $3 THEN public.pwq_policy_upload(payer,'item') ELSE public.pwq_wizard_upload_bytes(payer,'item') END
        FROM (SELECT coalesce((SELECT user_id FROM campaign_owners WHERE workspace_id=$1 AND campaign_id=$2),
           (SELECT user_id FROM memberships WHERE workspace_id=$1 AND role='owner')) AS payer) AS account")
        .bind(w).bind(c).bind(crate::entitlements::policy()).fetch_one(&mut **tx).await?;
    Ok((
        monster.clamp(0, 52_428_800) as usize,
        item.clamp(0, 2_097_152) as usize,
    ))
}

async fn limit(tx: &mut auth::Tx, w: Uuid, c: Uuid, id: Uuid) -> ApiResult<usize> {
    let kind:String=sqlx::query_scalar("SELECT draft->>'kind' FROM wizard_drafts WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3
        AND system='pf2e' AND draft->>'kind' IN ('monster','item')")
        .bind(w).bind(c).bind(id).fetch_one(&mut **tx).await?;
    let (monster, item) = limits(tx, w, c).await?;
    Ok(if kind == "monster" { monster } else { item })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Removal {
    id: Uuid,
    base: i64,
    png: String,
}

pub(super) async fn remove(
    State(state): State<AppState>,
    user: WizardUser,
    Path((w, c)): Path<(Uuid, Uuid)>,
    Json(body): Json<Removal>,
) -> ApiResult<Json<Value>> {
    if !body.png.is_empty() {
        return Err(INVALID);
    }
    let (mut tx, gm) = edit(&state.pool, &user, w, c).await?;
    advance(&mut tx, w, c, body.base, Some("pf2e")).await?;
    sqlx::query("DELETE FROM wizard_artwork WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 RETURNING id")
        .bind(w).bind(c).bind(body.id).fetch_one(&mut *tx).await?;
    snapshot((tx, gm), w, c).await
}

pub(super) async fn upload(
    State(state): State<AppState>,
    user: WizardUser,
    Path((w, c, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(version): Query<Version>,
    request: axum::extract::Request,
) -> ApiResult<Json<Value>> {
    static PERMITS: Semaphore = Semaphore::const_new(2);
    let large = ApiError(
        StatusCode::PAYLOAD_TOO_LARGE,
        "Image exceeds this campaign’s upload limit.",
    );
    origin().ok_or(DENIED)?;
    let (mut tx, _) = edit(&state.pool, &user, w, c).await?;
    if current(&mut tx, w, c).await?.1 != version.base {
        return Err(STALE);
    }
    let max = limit(&mut tx, w, c, id).await?;
    tx.rollback().await?;
    if request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        != Some("image/png")
    {
        return Err(ApiError(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Choose a PNG image.",
        ));
    }
    // Bound concurrent buffers as well as decoder allocations. Release the
    // transaction while reading the stream and recheck permissions on write.
    let permit = PERMITS.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Please retry the image upload",
        )
    })?;
    let input = axum::body::to_bytes(request.into_body(), max)
        .await
        .map_err(|_| large)?;
    let length = input.len();
    let png = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        materials::gallery::portrait(&input)
    })
    .await
    .map_err(|_| INVALID)??;
    let (mut tx, gm) = edit(&state.pool, &user, w, c).await?;
    advance(&mut tx, w, c, version.base, Some("pf2e")).await?;
    if length > limit(&mut tx, w, c, id).await? {
        return Err(STALE);
    }
    sqlx::query("INSERT INTO wizard_artwork(workspace_id,campaign_id,id,png,sha256)
        VALUES($1,$2,$3,$4,encode(sha256($4),'hex'))
        ON CONFLICT(workspace_id,campaign_id,id) DO UPDATE SET png=excluded.png,sha256=excluded.sha256,
        transfer=NULL,issuer_device=NULL,revision=NULL,relay_revision=NULL,expires=NULL")
        .bind(w).bind(c).bind(id).bind(png).execute(&mut *tx).await?;
    snapshot((tx, gm), w, c).await
}

pub(super) async fn preview(
    State(state): State<AppState>,
    user: WizardUser,
    Path((w, c, id)): Path<(Uuid, Uuid, Uuid)>,
    Query(version): Query<Version>,
) -> ApiResult<Json<String>> {
    let (mut tx, _) = design(&state.pool, &user, w, c).await?;
    if current(&mut tx, w, c).await?.1 != version.base {
        return Err(STALE);
    }
    let png: Vec<u8> = sqlx::query_scalar(
        "SELECT png FROM wizard_artwork WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Json(STANDARD.encode(png)))
}

pub(super) async fn attach(
    tx: &mut auth::Tx,
    (w, c): (Uuid, Uuid),
    body: &Review,
    user: &User,
    draft: &mut Value,
) -> ApiResult<()> {
    let key = auth::secret();
    let Some(hash):Option<String>=sqlx::query_scalar("UPDATE wizard_artwork SET
        transfer=$4,issuer_device=$5,expires=clock_timestamp()+interval '2 minutes',
        revision=$6,relay_revision=$7 WHERE workspace_id=$1 AND campaign_id=$2 AND id=$3 RETURNING sha256")
        .bind(w).bind(c).bind(body.id).bind(auth::digest(&key)).bind(user.device).bind(body.base)
        .bind(body.destination.as_ref().and_then(|target| target["revision"].as_i64()))
        .fetch_optional(&mut **tx).await? else {return Ok(())};
    if body.destination.is_none() {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Pair this campaign for signed Foundry review before sending artwork.",
        ));
    }
    let server = origin().ok_or(DENIED)?;
    let url = format!("{server}{}/api/v1/wizard/artwork/{key}", portal::base());
    draft["artwork"] = json!({"url":url,"sha256":hash});
    Ok(())
}

// Only a successful response bearing this private marker can override CORP.
#[derive(Clone)]
pub(crate) struct Transfer;

pub(super) async fn transfer(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> ApiResult<Response> {
    if code.len() != 64
        || !code
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(MISSING);
    }
    let digest = auth::digest(&code);
    let (w,c,id,device):(Uuid,Uuid,Uuid,Uuid)=sqlx::query_as("SELECT workspace_id,campaign_id,id,issuer_device
        FROM wizard_artwork WHERE transfer=$1 AND expires>clock_timestamp() AND issuer_device IS NOT NULL")
        .bind(&digest).fetch_one(&state.pool).await?;
    let issuer = auth::artwork_issuer(&state.pool, device)
        .await
        .map_err(|_| MISSING)?;
    let mut tx = authorise(&state.pool, &issuer, w, c)
        .await
        .map_err(|_| MISSING)?;
    copy::allow_export(&mut tx, w, c, issuer.id)
        .await
        .map_err(|_| MISSING)?;
    citations::recheck(&mut tx, w, c, issuer.id, id)
        .await
        .map_err(|_| MISSING)?;
    let (_, target) = relay::review_provider(&mut tx, w, c, issuer.id).await?;
    let revision = target["revision"].as_i64().ok_or(MISSING)?;
    let png: Vec<u8> = sqlx::query_scalar(
        "SELECT a.png FROM wizard_artwork a JOIN campaign_wizards cw
        USING (workspace_id,campaign_id) WHERE a.workspace_id=$1 AND a.campaign_id=$2 AND a.id=$3
        AND a.issuer_device=$4 AND a.transfer=$5 AND a.expires>clock_timestamp()
        AND a.revision=cw.revision AND a.relay_revision=$6 FOR SHARE OF a",
    )
    .bind(w)
    .bind(c)
    .bind(id)
    .bind(device)
    .bind(&digest)
    .bind(revision)
    .fetch_one(&mut *tx)
    .await?;
    let mut response = ([(header::CONTENT_TYPE, "image/png")], png).into_response();
    response.extensions_mut().insert(Transfer);
    Ok(response)
}
