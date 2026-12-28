//! Template sources require the same grant as authoring.
use super::*;
pub(super) async fn list(
    State(state): State<AppState>,
    user: User,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
) -> ApiResult<Json<Value>> {
    let tx = authorise(&state.pool, &user, wid, cid).await?;
    tx.commit().await?;
    Ok(Json(json!([])))
}
