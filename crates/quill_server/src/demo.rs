//! Public browser tour and a one-way native snapshot. No account, storage or upload handlers.
use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::{StatusCode, header},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    username: String,
    password: String,
}

// These are the public tour's fixed form values, never a database identity.
// Serve one immutable copy to every client. No bearer or cookie is issued.
async fn snapshot(
    Json(login): Json<Login>,
) -> Result<impl axum::response::IntoResponse, StatusCode> {
    if login.username != "demo" || login.password != "demo" {
        return Err(StatusCode::UNAUTHORIZED);
    }
    static SNAPSHOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let mut sample: Value =
            serde_json::from_str(include_str!("../web/demo/lantern-coast.json"))
                .expect("bundled tour");
        for item in sample["items"].as_array_mut().expect("bundled items") {
            let image: &[u8] = match item["cover"].as_str() {
                Some("chart") => include_bytes!("../web/demo/chart.png"),
                Some("beacon") => include_bytes!("../web/demo/beacon.png"),
                _ => continue,
            };
            item["png"] = Value::String(STANDARD.encode(image));
        }
        serde_json::json!({"format":1,"sample":sample}).to_string()
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        SNAPSHOT.as_str(),
    ))
}

pub(super) fn routes<S: Clone + Send + Sync + 'static>(
    portal: Option<&super::portal::Portal>,
    prefix: &str,
) -> Router<S> {
    super::portal::page(portal, prefix, true)
        .route(
            &format!("{prefix}/compatibility.json"),
            get(super::compatibility::read),
        )
        .route(
            &format!("{prefix}/api/v1/native/snapshot"),
            post(snapshot).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            &format!("{prefix}/power-word-quill.svg"),
            get(super::app_logo),
        )
        .route(
            &format!("{prefix}/app.js"),
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    concat!(
                        "const pwqMessages = ",
                        include_str!("../web/messages.json"),
                        // Classic tour forbids fetches. Keep its credits in this static script.
                        ";\nconst pwqDemoLicenses = ",
                        include_str!("../web/licenses.json"),
                        ";\nconst lanternCoast = ",
                        include_str!("../web/demo/lantern-coast.json"),
                        ";\n",
                        include_str!("../web/demo/demo.js"),
                        "\n",
                        include_str!("../web/confirm.js"),
                        include_str!("../web/player.js"),
                        "const pwqIcons = [`",
                        include_str!("../web/emoji-add.svg"),
                        "`,`",
                        include_str!("../web/home.svg"),
                        "`,`",
                        include_str!("../web/globe.svg"),
                        "`,`",
                        include_str!("../web/eye.svg"),
                        "`,`",
                        include_str!("../web/eye-closed.svg"),
                        "`];\n",
                        include_str!("../web/account.js"),
                        include_str!("../web/emoji.js"),
                        include_str!("../web/app.js"),
                    ),
                )
            }),
        )
        .route(
            &format!("{prefix}/style.css"),
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    concat!(
                        include_str!("../web/style.css"),
                        "\n",
                        include_str!("../web/demo/style.css"),
                        include_str!("../web/controls.css")
                    ),
                )
            }),
        )
        .route(
            &format!("{prefix}/chart.png"),
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../web/demo/chart.png").as_slice(),
                )
            }),
        )
        .route(
            &format!("{prefix}/beacon.png"),
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../web/demo/beacon.png").as_slice(),
                )
            }),
        )
}
