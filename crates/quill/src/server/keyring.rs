//! Passive Linux startup lookup. GPUI's interactive credential API explicitly
//! unlocks the collection and item, even when merely checking a saved login.

use oo7::dbus::Service;

pub(crate) async fn silent_read(key: &str) -> Option<Vec<u8>> {
    // Portal-backed file keyrings may themselves need a user prompt. Do not
    // look up a host credential instead, even if the sandbox permits D-Bus.
    if oo7::ashpd::is_sandboxed() || !key.starts_with("powerwordquill://server/") {
        return None;
    }
    let service = Service::encrypted().await.ok()?;
    // default_collection() may create a collection. Only use an existing one.
    let collection = service
        .with_alias(Service::DEFAULT_COLLECTION)
        .await
        .ok()??;
    if collection.is_locked().await.ok()? {
        return None;
    }
    // Match GPUI's exact credential schema, including the account label.
    let items = collection
        .search_items(&[("credential-key", key), ("username", super::SERVER_ACCOUNT)])
        .await
        .ok()?;
    let [item] = items.as_slice() else {
        return None;
    };
    if item.is_locked().await.ok()? {
        return None;
    }
    let secret = item.secret().await.ok()?;
    Some(secret.to_vec())
}
