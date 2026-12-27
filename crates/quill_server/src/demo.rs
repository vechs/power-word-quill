//! Public browser tour and a one-way native snapshot. No account, storage or upload handlers.
use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::{StatusCode, header},
    response::Html,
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

pub(super) fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let index = get(|| async { Html(include_str!("../web/demo/index.html")) });
    Router::new()
        .route(
            "/demo/api/v1/native/snapshot",
            post(snapshot).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/demo", index.clone())
        .route("/demo/", index)
        .route("/demo/power-word-quill.svg", get(super::app_logo))
        .route(
            "/demo/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    concat!(
                        "const pwqMessages = ",
                        include_str!("../web/messages.json"),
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
            "/demo/style.css",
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
            "/demo/chart.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../web/demo/chart.png").as_slice(),
                )
            }),
        )
        .route(
            "/demo/beacon.png",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/png")],
                    include_bytes!("../web/demo/beacon.png").as_slice(),
                )
            }),
        )
}
