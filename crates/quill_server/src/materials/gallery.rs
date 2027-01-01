//! One revision and audience for the text, image labels and image bytes.
//! Keep only labels in list responses. Never fetch an external resource.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Illustration {
    id: Uuid,
    alt: String,
    png: Option<String>,
}

pub(super) async fn validate(input: &str) -> ApiResult<()> {
    static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = DECODERS.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "Please retry the image upload",
        )
    })?;
    let encoded = input.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if encoded.len() > 699_052 {
            return Err(INVALID);
        }
        let bytes = STANDARD.decode(&encoded).map_err(|_| INVALID)?;
        if bytes.len() > 524_288 {
            return Err(INVALID);
        }
        decode(&bytes, 2048).map(|_| ())
    })
    .await
    .map_err(|_| INVALID)?
}

fn decode(bytes: &[u8], side: u32) -> ApiResult<(png::OutputInfo, Vec<u8>)> {
    if bytes.len() < 45
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || !bytes[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|n| (1..=side).contains(&u32::from_be_bytes(*n)))
    {
        return Err(INVALID);
    }
    // Reject trailing payloads, truncated streams, animation and corrupt pixels.
    let mut cursor = std::io::Cursor::new(bytes);
    let mut decoder = png::Decoder::new(&mut cursor);
    decoder.set_limits(png::Limits {
        bytes: 32 * 1024 * 1024,
    });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    if reader.info().animation_control.is_some() {
        return Err(INVALID);
    }
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= 64 * 1024 * 1024)
        .ok_or(INVALID)?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(|_| INVALID)?;
    reader.finish().map_err(|_| INVALID)?;
    drop(reader);
    if cursor.position() != bytes.len() as u64 {
        return Err(INVALID);
    }
    Ok((frame, pixels))
}

// Re-encode pixels without metadata. Halve large images until both Foundry
// bounds hold, including noisy images whose PNGs compress poorly.
pub(crate) fn portrait(bytes: &[u8]) -> ApiResult<Vec<u8>> {
    let (frame, mut pixels) = decode(bytes, 4096)?;
    let channels = frame.color_type.samples();
    let (mut width, mut height) = (frame.width as usize, frame.height as usize);
    loop {
        if width.max(height) <= 2048 {
            let mut output = Vec::new();
            let mut encoder = png::Encoder::new(&mut output, width as u32, height as u32);
            encoder.set_color(frame.color_type);
            encoder.set_depth(frame.bit_depth);
            let mut writer = encoder.write_header().map_err(|_| INVALID)?;
            writer.write_image_data(&pixels).map_err(|_| INVALID)?;
            writer.finish().map_err(|_| INVALID)?;
            if output.len() <= 2_097_152 {
                return Ok(output);
            }
        }
        let (w, h) = (width.div_ceil(2), height.div_ceil(2));
        let mut reduced = Vec::with_capacity(w * h * channels);
        for y in (0..height).step_by(2) {
            let below = (y + 1).min(height - 1);
            for x in (0..width).step_by(2) {
                let right = (x + 1).min(width - 1);
                for i in 0..channels {
                    let sample =
                        |y: usize, x: usize| u16::from(pixels[(y * width + x) * channels + i]);
                    reduced.push(
                        ((sample(y, x)
                            + sample(y, right)
                            + sample(below, x)
                            + sample(below, right)
                            + 2)
                            / 4) as u8,
                    );
                }
            }
        }
        width = w;
        height = h;
        pixels = reduced;
    }
}

pub(super) async fn prepare(
    tx: &mut auth::Tx,
    item: &Material,
    (wid, cid, id): (Uuid, Uuid, Uuid),
    author: Uuid,
    body: &mut Value,
) -> ApiResult<()> {
    if item.kind == "knowledge" {
        return if item.images.as_ref().is_some_and(|v| !v.is_empty()) {
            Err(INVALID)
        } else {
            Ok(())
        };
    }
    let Some(images) = &item.images else {
        return Ok(());
    };
    if images.len() > 4 {
        return Err(INVALID);
    }
    let old: Option<Value> = if item.base > 0 && images.iter().any(|i| i.png.is_none()) {
        sqlx::query_scalar(
            "SELECT COALESCE(body->'image_data','{}'::jsonb) FROM materials
            WHERE (workspace_id,campaign_id,id,author,version)=($1,$2,$3,$4,$5) FOR UPDATE",
        )
        .bind(wid)
        .bind(cid)
        .bind(id)
        .bind(author)
        .bind(item.base)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        None
    };
    let mut labels = Vec::with_capacity(images.len());
    let mut data = serde_json::Map::new();
    for image in images {
        let key = image.id.to_string();
        if image.id.is_nil()
            || data.contains_key(&key)
            || image.alt.trim().is_empty()
            || image.alt.len() > 240
            || image.alt.chars().any(char::is_control)
        {
            return Err(INVALID);
        }
        let png = match &image.png {
            Some(png) => {
                validate(png).await?;
                json!(png)
            }
            None => old
                .as_ref()
                .ok_or(ApiError(
                    StatusCode::CONFLICT,
                    "Material changed or unavailable",
                ))?
                .get(&key)
                .cloned()
                .ok_or(INVALID)?,
        };
        labels.push(json!({"id":image.id,"alt":image.alt}));
        data.insert(key, png);
    }
    if !labels.is_empty() {
        body["images"] = Value::Array(labels);
        body["image_data"] = Value::Object(data);
    }
    Ok(())
}

pub(super) async fn read(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid, id, image)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Query(q): Query<Base>,
) -> ApiResult<Json<String>> {
    let (mut tx, role) = allowed(&state, &user, wid, cid).await?;
    Ok(Json(sqlx::query_scalar("SELECT body->'image_data'->>$7 FROM materials
        WHERE workspace_id=$1 AND campaign_id=$2 AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='owner') OR (visibility='selected' AND $3=ANY(recipients)))
        AND id=$5 AND version=$6 AND (body->'image_data') ? $7 FOR SHARE")
        .bind(wid).bind(cid).bind(user.id).bind(role).bind(id).bind(q.base).bind(image.to_string()).fetch_one(&mut *tx).await?))
}
