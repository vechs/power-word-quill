//! Campaign-scoped static images and Unicode reaction validation.
use super::*;

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/workspaces/{wid}/campaigns/{cid}/emojis", get(list))
        .route(
            "/workspaces/{wid}/campaigns/{cid}/emojis/{name}",
            put(add)
                .delete(remove)
                .layer(DefaultBodyLimit::max(36 * 1024)),
        )
}

async fn list(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Vec<Value>>> {
    let (mut tx, _) = allowed(&state, &user, wid, cid).await?;
    Ok(Json(sqlx::query_scalar("SELECT jsonb_build_object('name',name,'png',png) FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2 ORDER BY name")
        .bind(wid).bind(cid).fetch_all(&mut *tx).await?))
}

async fn manage(
    state: &AppState,
    user: &User,
    wid: Uuid,
    cid: Uuid,
    name: &str,
) -> ApiResult<auth::Tx> {
    let (mut tx, role) = allowed(state, user, wid, cid).await?;
    if !matches!(role.as_str(), "owner" | "gm") {
        return Err(DENIED);
    }
    if !(1..=24).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(INVALID);
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("emoji/{wid}/{cid}"))
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

#[derive(Deserialize)]
struct Upload {
    png: String,
}

// Decode and re-encode only the pixels. Discard metadata, animation and trailing bytes.
fn sanitize(input: &str) -> ApiResult<String> {
    let bytes = STANDARD.decode(input).map_err(|_| INVALID)?;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 512 * 1024 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    let info = reader.info();
    if !(1..=96).contains(&info.width)
        || !(1..=96).contains(&info.height)
        || info.animation_control.is_some()
    {
        return Err(INVALID);
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or(INVALID)?];
    let frame = reader.next_frame(&mut pixels).map_err(|_| INVALID)?;
    reader.finish().map_err(|_| INVALID)?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, frame.width, frame.height);
    encoder.set_color(frame.color_type);
    encoder.set_depth(frame.bit_depth);
    let mut writer = encoder.write_header().map_err(|_| INVALID)?;
    writer
        .write_image_data(&pixels[..frame.buffer_size()])
        .map_err(|_| INVALID)?;
    writer.finish().map_err(|_| INVALID)?;
    if bytes.len() > 24576 {
        return Err(INVALID);
    }
    Ok(STANDARD.encode(bytes))
}

async fn add(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, name)): Path<(Uuid, Uuid, String)>,
    Json(body): Json<Upload>,
) -> ApiResult<Json<Value>> {
    let mut tx = manage(&state, &user, wid, cid, &name).await?;
    let png = sanitize(&body.png)?;
    let result=sqlx::query("INSERT INTO campaign_emojis(workspace_id,campaign_id,name,png)
        SELECT $1,$2,$3,$4 WHERE (SELECT count(*) FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2)<32
        ON CONFLICT DO NOTHING")
        .bind(wid).bind(cid).bind(name).bind(png).execute(&mut *tx).await?;
    if result.rows_affected() == 0 {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "Name already in use or campaign emoji limit reached.",
        ));
    }
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}

async fn remove(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, name)): Path<(Uuid, Uuid, String)>,
) -> ApiResult<Json<Value>> {
    let mut tx = manage(&state, &user, wid, cid, &name).await?;
    sqlx::query("DELETE FROM campaign_emojis WHERE workspace_id=$1 AND campaign_id=$2 AND name=$3 RETURNING name")
        .bind(wid).bind(cid).bind(&name).fetch_one(&mut *tx).await?;
    sqlx::query(
        "DELETE FROM material_reactions WHERE workspace_id=$1 AND campaign_id=$2 AND emoji=$3",
    )
    .bind(wid)
    .bind(cid)
    .bind(format!(":{name}:"))
    .execute(&mut *tx)
    .await?;
    crate::changes::workspace(&mut tx, wid).await?;
    tx.commit().await?;
    Ok(Json(json!({"ok":true})))
}
