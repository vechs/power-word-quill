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

pub(super) fn validate(encoded: &str) -> ApiResult<()> {
    if encoded.len() > 699_052 {
        return Err(INVALID);
    }
    // Clients also bound the pixel decoder. The server never renders PNGs.
    let bytes = STANDARD.decode(encoded).map_err(|_| INVALID)?;
    if bytes.len() > 512 * 1024
        || bytes.len() < 45
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || !bytes[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|n| (1..=2048).contains(&u32::from_be_bytes(*n)))
    {
        return Err(INVALID);
    }
    Ok(())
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
                validate(png)?;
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
        WHERE workspace_id=$1 AND campaign_id=$2 AND (author=$3 OR visibility='campaign' OR (visibility='gm' AND $4='gm') OR (visibility='selected' AND $3=ANY(recipients)))
        AND id=$5 AND version=$6 AND (body->'image_data') ? $7 FOR SHARE")
        .bind(wid).bind(cid).bind(user.id).bind(role).bind(id).bind(q.base).bind(image.to_string()).fetch_one(&mut *tx).await?))
}
