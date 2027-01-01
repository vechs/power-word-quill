//! Optional browser frontend. Only public build products are loaded. Neither the
//! containing directory nor the synthetic Studio snapshot is served here.
use axum::{
    Router,
    body::Bytes,
    http::{HeaderMap, HeaderValue, Uri, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use quill_config as env;
use sha2::{Digest, Sha256};
use std::{fs, io, path::Path};

/// Only a real, authenticated-library shell needs the same-origin referrer policy.
#[derive(Clone)]
pub(super) struct LibraryPage;

// Use the same unescaped path alphabet as quill_sync::signin. The public
// origin remains an origin (no path), including for the CORS comparison.
pub(super) fn parse_base(value: &str) -> Result<&str, &'static str> {
    let path = value.strip_suffix('/').unwrap_or(value);
    if matches!(path, "/health" | "/ready") {
        return Err("PWQ_BASE_PATH conflicts with a health probe");
    }
    if path.is_empty()
        || (path.len() <= 512
            && path.strip_prefix('/').is_some_and(|tail| {
                tail.split('/').all(|segment| {
                    !matches!(segment, "" | "." | "..")
                        && segment
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
                })
            }))
    {
        Ok(path)
    } else {
        Err("PWQ_BASE_PATH must be an absolute path such as /tools/pwq")
    }
}

static BASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub(super) fn configure_base(default: &str) -> Result<&'static str, &'static str> {
    let raw = match env::var("PWQ_BASE_PATH") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => default.to_owned(),
        Err(_) => return Err("Invalid PWQ_BASE_PATH"),
    };
    BASE.set(parse_base(&raw)?.to_owned())
        .map_err(|_| "Base path already configured")?;
    Ok(base())
}

pub(super) fn base() -> &'static str {
    BASE.get().map_or("", String::as_str)
}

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
                get(move |headers: HeaderMap| async move {
                    let mut response = asset.respond(&headers);
                    response.extensions_mut().insert(Immutable);
                    response
                }),
            );
        }
        app
    }
}

pub(super) struct Portal {
    scripts: Group,
    style: Group,
    binary: Group,
    licenses: Option<Asset>,
    hybrid: bool,
}

impl Portal {
    pub(super) fn configured() -> io::Result<Option<Self>> {
        env::var_os("PWQ_PORTAL_DIR")
            .map(|directory| Self::load(Path::new(&directory)))
            .transpose()
    }

    fn load(directory: &Path) -> io::Result<Self> {
        let mut js: Vec<_> = [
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
        // The hybrid Graph imports the shell's Rust controller, so these
        // lazy JS imports need the same content-addressed module prefix.
        let hybrid = directory.join("graph-svg.js").try_exists()?
            || directory.join("graph-pan.js").try_exists()?;
        if hybrid {
            for file in ["graph-svg.js", "graph-pan.js"] {
                js.push(Asset::load(directory, file, "text/javascript")?);
            }
        }
        Ok(Self {
            hybrid,
            licenses: match Asset::load(directory, "licenses.json", "application/json") {
                Ok(asset) => Some(asset),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            },
            scripts: Group::new(js),
            style: Group::new(vec![Asset::load(directory, "portal.css", "text/css")?]),
            binary: Group::new(vec![Asset::load(
                directory,
                "quill_studio_bg.wasm",
                "application/wasm",
            )?]),
        })
    }

    fn render(&self, prefix: &str, tour: bool) -> String {
        let demo = tour;
        let mode = if self.hybrid { " data-hybrid" } else { "" };
        let policy = if !tour {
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
</head><body data-base="{prefix}" data-demo="{demo}"{mode}>
<div id="pwq-loading" role="status">Opening Power Word Quill… <a href="?classic=1">Open classic interface</a></div>
</body></html>"#,
            self.style.digest, self.binary.digest, self.scripts.digest
        )
    }
}

pub(super) fn page<S: Clone + Send + Sync + 'static>(
    portal: Option<&Portal>,
    prefix: &str,
    tour: bool,
) -> Router<S> {
    // The classic client also works without PWQ_PORTAL_DIR. Only read the
    // packaged browser inventory, never an arbitrary package or file path.
    let licenses = portal
        .and_then(|p| p.licenses.clone())
        .unwrap_or_else(|| Asset {
            name: "licenses.json",
            content_type: "application/json",
            bytes: Bytes::from_static(include_bytes!("../web/licenses.json")),
            brotli: None,
        });
    let mut app = Router::new().route(
        &format!("{prefix}/licenses.json"),
        get(move |headers: HeaderMap| async move {
            if !tour && env::var_os("PWQ_PF2E_CACHE").is_some() {
                let asset = licenses.clone();
                let enriched = tokio::task::spawn_blocking(move || {
                    let mut notices = crate::wizard::templates::notices();
                    if notices.is_empty() {
                        return None;
                    }
                    let mut entries: Vec<serde_json::Value> =
                        serde_json::from_slice(&asset.bytes).ok()?;
                    let pos = entries
                        .iter()
                        .position(|e| e["name"] == "Game content")
                        .map_or(0, |i| i + 1);
                    entries.splice(pos..pos, notices.drain(..));
                    serde_json::to_vec(&entries).ok()
                })
                .await;
                if let Ok(Some(body)) = enriched {
                    return (
                        [
                            (header::CONTENT_TYPE, "application/json"),
                            (header::CACHE_CONTROL, "no-store"),
                        ],
                        body,
                    )
                        .into_response();
                }
            }
            licenses.respond(&headers)
        }),
    );
    let (template, original) = if tour {
        (include_str!("../web/demo/index.html"), "/demo")
    } else {
        (include_str!("../web/index.html"), "")
    };
    let classic = if prefix == original {
        Bytes::from_static(template.as_bytes())
    } else {
        Bytes::from(
            template
                .replace(&format!(r#"="{original}/"#), &format!(r#"="{prefix}/"#))
                .replace(
                    if tour {
                        r#"<body data-base="/demo">"#
                    } else {
                        "<body>"
                    },
                    &format!(r#"<body data-base="{prefix}">"#),
                ),
        )
    };
    let page = if let Some(bundle) = portal {
        for group in [&bundle.binary, &bundle.style, &bundle.scripts] {
            app = group.attach(app, prefix);
        }
        Bytes::from(bundle.render(prefix, tour))
    } else {
        classic.clone()
    };
    let index = get(move |uri: Uri| async move {
        let fallback = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
            .any(|(key, value)| key == "classic" && value == "1");
        let mut response = Html(if fallback { classic } else { page }).into_response();
        if !tour {
            response.extensions_mut().insert(LibraryPage);
        }
        response
    });
    if !prefix.is_empty() {
        app = app.route(prefix, index.clone());
    }
    // Do not catch unknown API, editor or static asset paths with an SPA fallback.
    if portal.is_some() {
        for route in [
            "sessions",
            "notebook",
            "journal",
            "board",
            "graph",
            "timeline",
            "prepare",
            "preferences",
            "campaigns",
            "settings",
            "workspace-admin",
            "campaign-admin",
            "campaign-transfers",
            "foundry",
            "wizard",
            "audio",
            "jobs",
            "personal",
            "workspace",
            "transfer",
        ] {
            app = app
                .route(&format!("{prefix}/{route}"), index.clone())
                .route(&format!("{prefix}/{route}/"), index.clone());
        }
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

    #[test]
    fn mount_paths_are_canonical_and_safe_in_routes_and_html() {
        assert_eq!(parse_base("/"), Ok(""));
        assert_eq!(parse_base(""), Ok(""));
        assert_eq!(parse_base("/apps/pwq-1/"), Ok("/apps/pwq-1"));
        for bad in [
            "https://example.org",
            "no-slash",
            "/../x",
            "/a/./b",
            "/%2f",
            "//x",
            "/x//",
            "/a?q",
            "/#fragment",
            "/a b",
            "/<script>",
            "/{path}",
            "/ready",
            "/health",
        ] {
            assert!(parse_base(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn deep_links_are_explicit_and_keep_the_library_origin_policy() {
        let dir = fixture();
        let bundle = Portal::load(dir.path()).expect("portal");
        let app = crate::security::protect(
            page(Some(&bundle), "/games/pwq", false)
                .merge(crate::demo::routes(Some(&bundle), "/tour")),
        )
        .expect("security");
        for path in [
            "settings",
            "workspace-admin",
            "campaign-admin",
            "campaign-transfers",
            "campaigns",
            "sessions",
            "preferences",
            "notebook",
            "journal",
            "graph",
            "board",
            "timeline",
            "prepare",
            "foundry",
            "wizard",
            "personal",
            "workspace",
            "transfer",
            "jobs",
            "audio",
        ] {
            let response = load(&app, &format!("/games/pwq/{path}"), "").await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[header::REFERRER_POLICY], "same-origin");
            assert!(
                text(response)
                    .await
                    .contains(r#"data-base="/games/pwq" data-demo="false""#)
            );
        }
        let tour = load(&app, "/tour/graph/", "").await;
        assert_eq!(tour.headers()[header::REFERRER_POLICY], "no-referrer");
        assert!(
            text(tour)
                .await
                .contains(r#"data-base="/tour" data-demo="true""#)
        );
        assert!(
            text(load(&app, "/tour/board?classic=1", "").await)
                .await
                .contains(r#"src="/tour/app.js""#)
        );
        for path in [
            "/",
            "/graph",
            "/games/pwq/other",
            "/games/pwq/wizard/entry",
            "/games/pwq/api/v1/unknown",
            "/tour/api/v1/workspaces",
            "/games/pwq/graph/secret",
        ] {
            assert_eq!(load(&app, path, "").await.status(), StatusCode::NOT_FOUND);
        }
    }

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
    async fn notices_follow_the_base_path_and_prefer_the_packaged_browser_inventory() {
        let dir = fixture();
        fs::write(dir.path().join("licenses.json"), "[]").expect("asset");
        fs::write(dir.path().join("licenses.json.br"), "compressed").expect("compressed");
        let bundle = Portal::load(dir.path()).expect("portal");
        for (prefix, demo) in [("", false), ("/library", false), ("/demo", true)] {
            let path = format!("{prefix}/licenses.json");
            let classic = page(None, prefix, demo);
            let body = text(load(&classic, &path, "").await).await;
            assert!(body.contains("Power Word Quill") && body.contains("CJ Pais"));
            let full = page(Some(&bundle), prefix, demo);
            let response = load(&full, &path, "br").await;
            assert!(response.extensions().get::<Immutable>().is_none());
            assert_eq!(response.headers()[header::CONTENT_ENCODING], "br");
            assert_eq!(text(response).await, "compressed");
            assert_eq!(text(load(&full, &path, "").await).await, "[]");
        }
    }

    #[tokio::test]
    async fn opt_in_uses_only_the_wasm_shell_and_preserves_classic_and_demo_boundaries() {
        let dir = fixture();
        let bundle = Portal::load(dir.path()).expect("portal");
        let demo = crate::security::protect(crate::demo::routes(Some(&bundle), "/demo"))
            .expect("security");
        let full =
            page(Some(&bundle), "", false).merge(crate::demo::routes(Some(&bundle), "/demo"));
        let classic = page(None, "", false).merge(crate::demo::routes(None, "/demo"));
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
    async fn hybrid_graph_uses_the_shell_modules_and_never_serves_a_second_runtime() {
        let dir = fixture();
        let plain = Portal::load(dir.path()).expect("full portal");
        assert!(!plain.render("", false).contains("data-hybrid"));
        fs::write(dir.path().join("graph-svg.js"), "graph-svg.js").expect("asset");
        assert!(Portal::load(dir.path()).is_err());
        fs::write(dir.path().join("graph-pan.js"), "graph-pan.js").expect("asset");
        let hybrid = Portal::load(dir.path()).expect("complete hybrid");
        assert_eq!(plain.binary.digest, hybrid.binary.digest);
        assert_ne!(plain.scripts.digest, hybrid.scripts.digest);

        // Leftovers from a previous build must never enter the asset manifest.
        let retired = ["graph-host.js", "quill_graph.js", "quill_graph_bg.wasm"];
        for file in retired {
            fs::write(dir.path().join(file), file).expect("stale asset");
        }
        let rebuilt = Portal::load(dir.path()).expect("rebuilt hybrid");
        assert_eq!(hybrid.scripts.digest, rebuilt.scripts.digest);
        for prefix in ["", "/demo"] {
            let shell = rebuilt.render(prefix, !prefix.is_empty());
            assert!(shell.contains("data-hybrid"));
            assert!(!shell.contains("graph-"));
            let app = page(Some(&rebuilt), prefix, !prefix.is_empty());
            let base = format!("{prefix}/portal/{}", rebuilt.scripts.digest);
            for file in ["graph-svg.js", "graph-pan.js"] {
                let response = load(&app, &format!("{base}/{file}"), "").await;
                assert_eq!(response.headers()[header::CONTENT_TYPE], "text/javascript");
                assert_eq!(text(response).await, file);
            }
            for file in retired {
                let response = load(&app, &format!("{base}/{file}"), "").await;
                assert_eq!(response.status(), StatusCode::NOT_FOUND);
            }
        }
    }

    #[tokio::test]
    async fn negotiate_versioned_assets_and_keep_a_stable_binary_url_across_ui_changes() {
        let dir = fixture();
        let bundle = Portal::load(dir.path()).expect("bundle");
        let app = crate::security::protect(page(Some(&bundle), "", false)).expect("security");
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
