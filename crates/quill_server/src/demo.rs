//! Optional public, static tour. No database, authentication or media handlers.
use axum::{Router, http::header, response::Html, routing::get};

pub(super) fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    let index = get(|| async { Html(include_str!("../web/demo/index.html")) });
    Router::new()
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
