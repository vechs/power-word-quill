//! Opaque storage only. Grant checks, accounting and checksums live in PWQ.
//! The service origin is operator-configured. No path comes from a backup body.
use super::*;
use reqwest::{Method, RequestBuilder};

const LIMIT: usize = 32 * 1024 * 1024;

fn request(p: &Plugin, payer: Uuid, id: Uuid, method: Method) -> ApiResult<RequestBuilder> {
    let service = p.remote.as_ref().filter(|_| p.backups).ok_or(UNAVAILABLE)?;
    let key = service.backup_key.as_ref().ok_or(UNAVAILABLE)?;
    Ok(service
        .client
        .request(
            method,
            format!("{}/v1/backups/{payer}/{id}", service.origin),
        )
        .timeout(Duration::from_secs(45))
        .bearer_auth(key))
}

async fn acknowledge(request: RequestBuilder) -> ApiResult<()> {
    let response = request.send().await.map_err(|_| UNAVAILABLE)?;
    match response.status() {
        StatusCode::NO_CONTENT => Ok(()),
        StatusCode::CONFLICT => Err(ApiError(StatusCode::CONFLICT, "Snapshot already exists")),
        _ => Err(UNAVAILABLE),
    }
}

pub(super) async fn put(p: &Plugin, payer: Uuid, id: Uuid, data: Vec<u8>) -> ApiResult<()> {
    if data.is_empty() || data.len() > LIMIT {
        return Err(INVALID);
    }
    acknowledge(
        request(p, payer, id, Method::PUT)?
            .header(header::CONTENT_TYPE, "application/gzip")
            .body(data),
    )
    .await
}

pub(super) async fn get(p: &Plugin, payer: Uuid, id: Uuid, size: usize) -> ApiResult<Vec<u8>> {
    if !(1..=LIMIT).contains(&size) {
        return Err(INVALID);
    }
    let mut response = request(p, payer, id, Method::GET)?
        .send()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if response.status() != StatusCode::OK
        || response.content_length().is_some_and(|n| n != size as u64)
    {
        return Err(UNAVAILABLE);
    }
    let mut data = Vec::with_capacity(size);
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if chunk.len() > size - data.len() {
            return Err(UNAVAILABLE);
        }
        data.extend_from_slice(&chunk);
    }
    if data.len() != size {
        return Err(UNAVAILABLE);
    }
    Ok(data)
}

pub(super) async fn delete(p: &Plugin, payer: Uuid, id: Uuid) -> ApiResult<()> {
    acknowledge(request(p, payer, id, Method::DELETE)?).await
}
