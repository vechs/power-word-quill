//! Public deployment contract. No campaign or peer inventory is public.
use super::*;
use std::sync::LazyLock;

static MANIFEST: LazyLock<Value> = LazyLock::new(|| {
    let mut doc: Value = serde_json::from_str(include_str!("compatibility.json"))
        .expect("bundled compatibility contract");
    let version = option_env!("PWQ_RELEASE_TAG").filter(|tag| !tag.is_empty());
    for component in ["server", "desktop", "android"] {
        doc[component]["release"] = json!(version);
    }
    doc["server"]["revision"] = json!(option_env!("PWQ_BUILD_REVISION").filter(|s| !s.is_empty()));
    doc
});

pub(super) async fn read() -> Json<Value> {
    Json(MANIFEST.clone())
}

pub(super) fn api_header() -> String {
    MANIFEST["server"]["apis"]
        .as_array()
        .expect("API list")
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_native_clients_have_a_supported_api() {
        assert_eq!(MANIFEST["schema"], 1);
        for client in ["desktop", "android"] {
            assert!(
                MANIFEST["server"]["apis"]
                    .as_array()
                    .expect("versions")
                    .contains(&MANIFEST[client]["requires_api"])
            );
        }
        assert!(api_header().split(',').any(|v| v == "1"));
        assert!(MANIFEST["relay"].get("world").is_none());
    }
}
