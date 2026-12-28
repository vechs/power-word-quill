//! Optional GPUI frontend. Only public build products are loaded. Neither the
//! containing directory nor the synthetic Studio snapshot is served here.
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, HeaderValue, Uri, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{env, fs, io, path::Path};

/// Marks responses from the content-addressed asset handlers alone.
#[derive(Clone)]
pub(super) struct Immutable;

#[derive(Clone)]
struct Asset {
    name: &'static str,
    content_type: &'static str,
    bytes: Bytes,
    brotli: Option<Bytes>,
}

impl Asset {
    fn load(directory: &Path, name: &'static str, content_type: &'static str) -> io::Result<Self> {
        fn read(path: &Path) -> io::Result<Bytes> {
            if !path.symlink_metadata()?.is_file() {
                return Err(io::Error::other("Expected a regular portal asset"));
            }
            fs::read(path).map(Bytes::from)
        }
        let bytes = read(&directory.join(name))?;
        let brotli = match read(&directory.join(format!("{name}.br"))) {
            Ok(encoded) => Some(encoded),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self {
            name,
            content_type,
            bytes,
            brotli,
        })
    }

    fn respond(self, headers: &HeaderMap) -> Response {
        let compressed = self.brotli.filter(|_| accepts_brotli(headers));
        let has_encoding = compressed.is_some();
        let mut response = (
            [
                (header::CONTENT_TYPE, self.content_type),
                (header::VARY, "Accept-Encoding"),
            ],
            compressed.unwrap_or(self.bytes),
        )
            .into_response();
        if has_encoding {
            response
                .headers_mut()
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static("br"));
        }
        response.extensions_mut().insert(Immutable);
        response
    }
}

fn accepts_brotli(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .flat_map(|h| h.to_str().unwrap_or_default().split(','))
        .any(|token| {
            let mut parts = token.split(';').map(str::trim);
            parts
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case("br"))
                && parts.all(|param| {
                    param.split_once('=').is_some_and(|(name, quality)| {
                        name.trim().eq_ignore_ascii_case("q")
                            && quality
                                .trim()
                                .parse::<f32>()
                                .is_ok_and(|q| q > 0. && q <= 1.)
                    })
                })
        })
}

// Fingerprint the JS modules together so relative imports work without an
// import map. Editing the controller must not invalidate the large WASM file.
struct Group {
    digest: String,
    files: Vec<Asset>,
}

impl Group {
    fn new(files: Vec<Asset>) -> Self {
        let mut hash = Sha256::new();
        for asset in &files {
            hash.update(asset.name);
            for data in [Some(&asset.bytes), asset.brotli.as_ref()]
                .into_iter()
                .flatten()
            {
                hash.update((data.len() as u64).to_be_bytes());
                hash.update(data);
            }
        }
        Self {
            digest: URL_SAFE_NO_PAD.encode(hash.finalize()),
            files,
        }
    }

    fn attach<S: Clone + Send + Sync + 'static>(
        &self,
        mut app: Router<S>,
        prefix: &str,
    ) -> Router<S> {
        for asset in &self.files {
            let url = format!("{prefix}/portal/{}/{}", self.digest, asset.name);
            let asset = asset.clone();
            app = app.route(
                &url,
                get(move |headers: HeaderMap| async move { asset.respond(&headers) }),
            );
        }
        app
    }
}

pub(super) struct Portal {
    scripts: Group,
    style: Group,
    binary: Group,
    graph: Option<Group>,
}

impl Portal {
    pub(super) fn configured() -> io::Result<Option<Self>> {
        env::var_os("PWQ_PORTAL_DIR")
            .map(|directory| Self::load(Path::new(&directory)))
            .transpose()
    }

    fn load(directory: &Path) -> io::Result<Self> {
        let js = [
            "portal.js",
            "drawable.js",
            "account-host.js",
            "session-host.js",
            "microphone-io.js",
            "notebook-host.js",
            "quill_studio.js",
        ]
        .into_iter()
        .map(|name| Asset::load(directory, name, "text/javascript"))
        .collect::<io::Result<_>>()?;
        // An independently cacheable optional module. Reject an incomplete
        // hybrid build instead of silently launching the wrong renderer.
        let graph = if directory.join("graph-host.js").try_exists()?
            || directory.join("quill_graph.js").try_exists()?
            || directory.join("quill_graph_bg.wasm").try_exists()?
        {
            Some(Group::new(vec![
                Asset::load(directory, "graph-host.js", "text/javascript")?,
                Asset::load(directory, "quill_graph.js", "text/javascript")?,
                Asset::load(directory, "quill_graph_bg.wasm", "application/wasm")?,
            ]))
        } else {
            None
        };
        Ok(Self {
            graph,
            scripts: Group::new(js),
            style: Group::new(vec![Asset::load(directory, "portal.css", "text/css")?]),
            binary: Group::new(vec![Asset::load(
                directory,
                "quill_studio_bg.wasm",
                "application/wasm",
            )?]),
        })
    }

    fn render(&self, prefix: &str) -> String {
        let demo = if prefix.is_empty() { "false" } else { "true" };
        let graph = self.graph.as_ref().map_or_else(String::new, |module| {
            format!(
                r#" data-graph="{prefix}/portal/{}/graph-host.js""#,
                module.digest
            )
        });
        let policy = if prefix.is_empty() {
            ""
        } else {
            r#"<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'; form-action 'none'; base-uri 'none'">"#
        };
        format!(
            r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
{policy}<title>Power Word Quill</title>
<link rel="icon" href="{prefix}/power-word-quill.svg" type="image/svg+xml">
<link rel="stylesheet" href="{prefix}/portal/{}/portal.css">
<link id="pwq-binary" rel="preload" as="fetch" type="application/wasm" crossorigin href="{prefix}/portal/{}/quill_studio_bg.wasm">
<script type="module" src="{prefix}/portal/{}/portal.js"></script>
</head><body data-demo="{demo}"{graph}>
<div id="pwq-loading" role="status">Opening Power Word Quill… <a href="?classic=1">Open classic interface</a></div>
</body></html>"#,
            self.style.digest, self.binary.digest, self.scripts.digest
        )
    }
}

pub(super) fn page<S: Clone + Send + Sync + 'static>(
    portal: Option<&Portal>,
    prefix: &'static str,
    classic: &'static str,
) -> Router<S> {
    let mut app = Router::new();
    let page = if let Some(bundle) = portal {
        for group in [&bundle.binary, &bundle.style, &bundle.scripts] {
            app = group.attach(app, prefix);
        }
        if let Some(graph) = &bundle.graph {
            app = graph.attach(app, prefix);
        }
        Bytes::from(bundle.render(prefix))
    } else {
        Bytes::from_static(classic.as_bytes())
    };
    let index = get(move |uri: Uri| async move {
        let fallback = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
            .any(|(key, value)| key == "classic" && value == "1");
        if fallback {
            Html(Bytes::from_static(classic.as_bytes()))
        } else {
            Html(page)
        }
    });
    if !prefix.is_empty() {
        app = app.route(prefix, index.clone());
    }
    app.route(&format!("{prefix}/"), index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        extract::ConnectInfo,
        http::{Request, StatusCode},
    };
    use std::net::SocketAddr;
    use tower::ServiceExt;

    const HOME: &str = include_str!("../web/index.html");
    const DEMO: &str = include_str!("../web/demo/index.html");
    const BINARY: &str = "quill_studio_bg.wasm";

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in [
            "portal.js",
            "drawable.js",
            "account-host.js",
            "session-host.js",
            "microphone-io.js",
            "notebook-host.js",
            "portal.css",
            "quill_studio.js",
            BINARY,
            "quill_studio_bg.wasm.br",
            "lantern-coast.json",
        ] {
            fs::write(dir.path().join(name), name).expect("asset");
        }
        dir
    }

    async fn load(app: &Router, path: &str, encoding: &str) -> Response {
        let request = Request::builder()
            .uri(path)
            .extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 20], 6123))))
            .header(header::ACCEPT_ENCODING, encoding)
            .body(Body::empty())
            .expect("test request");
        app.clone().oneshot(request).await.expect("response")
    }

    async fn text(response: Response) -> String {
        assert_eq!(response.status(), StatusCode::OK);
        String::from_utf8(
            to_bytes(response.into_body(), 100_000)
                .await
                .expect("body")
                .to_vec(),
        )
        .expect("text")
    }

    #[tokio::test]
    async fn opt_in_uses_only_the_wasm_shell_and_preserves_classic_and_demo_boundaries() {
        let dir = fixture();
        let bundle = Portal::load(dir.path()).expect("portal");
        let demo = crate::security::protect(crate::demo::routes(Some(&bundle))).expect("security");
        let full = page(Some(&bundle), "", HOME).merge(crate::demo::routes(Some(&bundle)));
        let classic = page(None, "", HOME).merge(crate::demo::routes(None));
        for (route, prefix, original) in [
            ("/", "", HOME),
            ("/demo", "/demo", DEMO),
            ("/demo/", "/demo", DEMO),
        ] {
            assert_eq!(text(load(&classic, route, "").await).await, original);
            assert_eq!(
                text(load(&full, &format!("{route}?other=1&classic=1"), "").await).await,
                original
            );
            let html = text(load(&full, route, "").await).await;
            assert!(!html.contains("pwq-controller"));
            assert!(!html.contains("<form"));
            assert!(html.contains("id=\"pwq-loading\""));
            assert!(html.contains("href=\"?classic=1\""));
            assert!(html.contains(&format!("id=\"pwq-binary\" rel=\"preload\" as=\"fetch\" type=\"application/wasm\" crossorigin href=\"{prefix}/portal/{}/{BINARY}\"", bundle.binary.digest)));
            let script = format!("{prefix}/portal/{}/portal.js", bundle.scripts.digest);
            assert!(html.contains(&script));
            assert!(!html.contains("/app.js"));
            assert_eq!(text(load(&full, &script, "br").await).await, "portal.js");
            if !prefix.is_empty() {
                assert!(html.contains("data-demo=\"true\""));
                let response = load(&demo, route, "").await;
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
                assert_eq!(text(response).await, html);
            }
        }
        let bad_path = format!("/demo/portal/{}/lantern-coast.json", bundle.scripts.digest);
        let admin_path = format!("/portal/{}/portal.js", bundle.scripts.digest);
        for route in [
            "/",
            "/api/v1/workspaces",
            "/editor/",
            &bad_path,
            &admin_path,
        ] {
            let response = load(&demo, route, "br").await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }
    }

    #[tokio::test]
    async fn hybrid_graph_is_optional_separately_versioned_and_never_preloaded() {
        let dir = fixture();
        let plain = Portal::load(dir.path()).expect("full portal");
        assert!(!plain.render("").contains("data-graph"));
        for name in ["graph-host.js", "quill_graph.js", "quill_graph_bg.wasm"] {
            if name != "graph-host.js" {
                assert!(Portal::load(dir.path()).is_err());
            }
            fs::write(dir.path().join(name), name).expect("asset");
        }
        let hybrid = Portal::load(dir.path()).expect("complete hybrid");
        assert_eq!(plain.binary.digest, hybrid.binary.digest);
        let digest = &hybrid.graph.as_ref().expect("graph").digest;
        for prefix in ["", "/demo"] {
            let shell = hybrid.render(prefix);
            assert!(shell.contains(&format!(
                r#"data-graph="{prefix}/portal/{digest}/graph-host.js""#
            )));
            assert!(!shell.contains("quill_graph_bg.wasm"));
            let app = page(Some(&hybrid), prefix, HOME);
            let response = load(
                &app,
                &format!("{prefix}/portal/{digest}/quill_graph_bg.wasm"),
                "",
            )
            .await;
            assert_eq!(response.headers()[header::CONTENT_TYPE], "application/wasm");
            assert_eq!(text(response).await, "quill_graph_bg.wasm");
        }
    }

    #[tokio::test]
    async fn negotiate_versioned_assets_and_keep_a_stable_binary_url_across_ui_changes() {
        let dir = fixture();
        let bundle = Portal::load(dir.path()).expect("bundle");
        let app = crate::security::protect(page(Some(&bundle), "", HOME)).expect("security");
        let url = format!("/portal/{}/{BINARY}", bundle.binary.digest);
        for (encoding, compressed) in [
            ("", false),
            ("gzip, br;q=0", false),
            ("gzip, BR; q=0.75", true),
            ("br", true),
        ] {
            let response = load(&app, &url, encoding).await;
            let h = response.headers();
            assert_eq!(h[header::CONTENT_TYPE], "application/wasm");
            assert_eq!(
                h[header::CACHE_CONTROL],
                "public, max-age=31536000, immutable"
            );
            assert!(
                h.get_all(header::VARY)
                    .iter()
                    .any(|v| v == "Accept-Encoding")
            );
            assert_eq!(
                h.get(header::CONTENT_ENCODING).is_some_and(|v| v == "br"),
                compressed
            );
            let expected = if compressed {
                "quill_studio_bg.wasm.br"
            } else {
                BINARY
            };
            assert_eq!(text(response).await, expected);
        }
        fs::write(dir.path().join("account-host.js"), "new").expect("rebuild JS");
        let next = Portal::load(dir.path()).expect("new bundle");
        assert_ne!(next.scripts.digest, bundle.scripts.digest);
        assert_eq!(next.binary.digest, bundle.binary.digest);
        fs::write(dir.path().join(BINARY), "new").expect("rebuild WASM");
        let rebuilt = Portal::load(dir.path()).expect("rebuilt bundle");
        assert_ne!(rebuilt.binary.digest, bundle.binary.digest);
        assert_eq!(text(load(&app, &url, "").await).await, BINARY);
    }

    #[test]
    fn reject_incomplete_asset_directories() {
        let dir = fixture();
        fs::remove_file(dir.path().join(BINARY)).expect("remove dummy");
        assert!(Portal::load(dir.path()).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("lantern-coast.json", dir.path().join(BINARY))
                .expect("symlink");
            assert!(Portal::load(dir.path()).is_err());
        }
    }
}
