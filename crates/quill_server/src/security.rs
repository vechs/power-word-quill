//! Public HTTP boundary shared by the library and standalone demonstration.
use super::*;
use axum::{
    error_handling::HandleErrorLayer,
    extract::{ConnectInfo, Request},
    http::{HeaderValue, Method},
    middleware::{self, Next},
};
use std::net::{IpAddr, SocketAddr};
use tower::{ServiceBuilder, timeout::TimeoutLayer};
use tower_governor::{
    GovernorError, GovernorLayer, governor::GovernorConfigBuilder, key_extractor::KeyExtractor,
};
use tower_http::{
    catch_panic::CatchPanicLayer, cors::CorsLayer, limit::RequestBodyLimitLayer,
    timeout::RequestBodyTimeoutLayer,
};

#[derive(Clone)]
pub(super) struct PublicError;

#[derive(Clone)]
struct ClientIp(Arc<[IpAddr]>);
impl KeyExtractor for ClientIp {
    type Key = IpAddr;
    fn extract<T>(&self, req: &axum::http::Request<T>) -> Result<IpAddr, GovernorError> {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .ok_or(GovernorError::UnableToExtractKey)?
            .0
            .ip()
            .to_canonical();
        // Caddy must overwrite this field. Never trust arbitrary forwarding chains.
        if self.0.contains(&peer)
            && let Some(ip) = req
                .headers()
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<IpAddr>().ok())
        {
            return Ok(ip.to_canonical());
        }
        Ok(peer)
    }
}

pub(super) fn trusted_proxies() -> Result<Vec<IpAddr>, &'static str> {
    env::var("PWQ_TRUSTED_PROXY_IPS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::parse::<IpAddr>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "PWQ_TRUSTED_PROXY_IPS must contain IP addresses")
}

pub(super) fn limit<S: Clone + Send + Sync + 'static>(
    app: Router<S>,
    millis: u64,
    burst: u32,
) -> Result<Router<S>, &'static str> {
    let proxies = trusted_proxies()?;
    let config = GovernorConfigBuilder::default()
        .key_extractor(ClientIp(proxies.into()))
        .per_millisecond(millis)
        .burst_size(burst)
        .finish()
        .ok_or("Invalid rate limit")?;
    let buckets = Arc::clone(config.limiter());
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            buckets.retain_recent();
        }
    });
    Ok(app.layer(GovernorLayer::new(config).error_handler(|error| {
        if let GovernorError::TooManyRequests { wait_time, .. } = error {
            let mut response =
                ApiError(StatusCode::TOO_MANY_REQUESTS, "Please try again shortly").into_response();
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, wait_time.max(1).into());
            response
        } else {
            super::INVALID.into_response()
        }
    })))
}

async fn headers(req: Request, next: Next) -> Response {
    // With no-referrer, Firefox sends Origin: null for same-origin POSTs.
    // Scope the exception to the library shell, including ?classic=1. OAuth
    // callbacks, the demo and API responses keep their stricter policy.
    let mut response = next.run(req).await;
    let status = response.status();
    let library =
        response.extensions().get::<portal::LibraryPage>().is_some() && status.is_success();
    let referrer = if library {
        "same-origin"
    } else {
        "no-referrer"
    };
    // Axum's extractor diagnostics can include input fragments and Rust type names.
    // Keep protocol headers (e.g. Content-Range, Allow) when replacing the body.
    if status.is_server_error()
        || (status.is_client_error() && response.extensions().get::<PublicError>().is_none())
    {
        let msg = match status {
            StatusCode::PAYLOAD_TOO_LARGE => "Upload too large",
            StatusCode::REQUEST_TIMEOUT => "Request timed out",
            StatusCode::NOT_FOUND => "Not found",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "Unsupported file or request format",
            s if s.is_server_error() => "Service unavailable. Please try again later.",
            _ => "Invalid request",
        };
        *response.body_mut() = ApiError(status, msg).into_response().into_body();
        let h = response.headers_mut();
        h.remove(header::CONTENT_LENGTH);
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
    }
    let cache = if status.is_success() && response.extensions().get::<portal::Immutable>().is_some()
    {
        "public, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    let artwork = status.is_success()
        && response
            .extensions()
            .get::<wizard::artwork::Transfer>()
            .is_some();
    let h = response.headers_mut();
    if artwork {
        h.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
    }
    for (key, value) in [
        ("cache-control", cache),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", referrer),
        ("x-frame-options", "DENY"),
        ("strict-transport-security", "max-age=31536000"),
        (
            "permissions-policy",
            "camera=(), geolocation=(), microphone=(self)",
        ),
        (
            "cross-origin-resource-policy",
            if artwork {
                "cross-origin"
            } else {
                "same-origin"
            },
        ),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; frame-ancestors 'none'; object-src 'none'; form-action 'self'; base-uri 'none'",
        ),
    ] {
        h.insert(key, HeaderValue::from_static(value));
    }
    // Only a library shell can connect to trusted WSS origins. Neither an
    // API response nor the demo inherits a campaign's external connections.
    if library {
        let sockets = relay::connections();
        if !sockets.is_empty()
            && let Some(policy) = h
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok())
            && let Ok(value) = HeaderValue::from_str(&policy.replace(
                "connect-src 'self';",
                &format!("connect-src 'self'{sockets};"),
            ))
        {
            h.insert(header::CONTENT_SECURITY_POLICY, value);
        }
    }
    response
}

fn bounded(app: Router, duration: Duration) -> Router {
    app.layer(
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(|_: tower::BoxError| async {
                StatusCode::REQUEST_TIMEOUT
            }))
            .layer(TimeoutLayer::new(duration))
            .layer(RequestBodyLimitLayer::new(64 * 1024 * 1024))
            .layer(RequestBodyTimeoutLayer::new(Duration::from_secs(30))),
    )
}

pub(super) fn protect(app: Router) -> Result<Router, &'static str> {
    let origin = env::var("PWQ_PUBLIC_ORIGIN").unwrap_or_default();
    configure(app, &origin)
}

/// Use exactly the CORS origin when generating links for external recipients.
pub(super) fn public_origin(origin: &str) -> Result<String, &'static str> {
    let url = url::Url::parse(origin).map_err(|_| "Invalid PWQ_PUBLIC_ORIGIN")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("PWQ_PUBLIC_ORIGIN must be an HTTPS origin");
    }
    Ok(url.origin().ascii_serialization())
}

pub(super) fn configure(app: Router, origin: &str) -> Result<Router, &'static str> {
    // The deadline covers extraction and the handler, not a response stream or a
    // WebSocket after upgrade. Object storage requests have their own 90s timer.
    let mut app = bounded(app, Duration::from_secs(180));
    let mut cors = CorsLayer::new();
    if !origin.is_empty() {
        let value = HeaderValue::from_str(&public_origin(origin)?)
            .map_err(|_| "Invalid PWQ_PUBLIC_ORIGIN")?;
        cors = cors
            .allow_origin([value.clone()])
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::PATCH,
                Method::HEAD,
            ])
            .allow_headers([
                header::AUTHORIZATION,
                header::CONTENT_TYPE,
                header::IF_MATCH,
                header::CONTENT_RANGE,
                header::HeaderName::from_static("upload-id"),
            ]);
        app = app.layer(middleware::from_fn(move |req: Request, next: Next| {
            let foreign = req
                .headers()
                .get(header::ORIGIN)
                .is_some_and(|v| *v != value);
            async move {
                if foreign
                    && (!req.method().is_safe() || req.headers().contains_key(header::UPGRADE))
                {
                    return DENIED.into_response();
                }
                next.run(req).await
            }
        }));
    }
    Ok(limit(app.layer(cors), 20, 512)?
        .layer(CatchPanicLayer::new())
        .layer(middleware::from_fn(headers)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        routing::post,
    };
    use tower::ServiceExt;

    fn request() -> axum::http::request::Builder {
        Request::builder().extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 3], 1111))))
    }

    #[tokio::test]
    async fn browser_sign_in_preserves_origin_only_on_the_library_page() {
        let app = portal::page(None, "", false)
            .merge(crate::demo::routes(None, "/demo"))
            .route("/api/v1/oauth/callback/discord", get(|| async { "ok" }));
        let app = configure(app, "https://library.example").expect("origin");
        for (uri, policy) in [
            ("/", "same-origin"),
            ("/?classic=1", "same-origin"),
            ("/demo", "no-referrer"),
            ("/api/v1/oauth/callback/discord", "no-referrer"),
        ] {
            let response = app
                .clone()
                .oneshot(request().uri(uri).body(Body::empty()).expect("request"))
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()[header::REFERRER_POLICY], policy, "{uri}");
        }
    }

    #[tokio::test]
    async fn origins_headers_and_body_limits() {
        const HOME: &str = "https://library.example";
        let app =
            configure(Router::new().route("/", post(|| async { "ok" })), HOME).expect("origin");
        let run = |origin, size: u64| {
            app.clone().oneshot(
                request()
                    .method(Method::POST)
                    .header(header::ORIGIN, origin)
                    .header(header::CONTENT_LENGTH, size)
                    .body(Body::empty())
                    .expect("request"),
            )
        };
        let valid = run(HOME, 0).await.expect("response");
        assert_eq!(valid.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], HOME);
        assert_eq!(
            valid.headers()[header::STRICT_TRANSPORT_SECURITY],
            "max-age=31536000"
        );
        assert_eq!(valid.headers()["x-frame-options"], "DENY");
        assert_eq!(
            run("null", 0).await.expect("opaque origin").status(),
            StatusCode::FORBIDDEN
        );
        let foreign = run("https://other.example", 0).await.expect("response");
        assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
        assert!(
            !foreign
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
        assert_eq!(
            run(HOME, 64 * 1024 * 1024).await.expect("limit").status(),
            StatusCode::OK
        );
        assert_eq!(
            run(HOME, 64 * 1024 * 1024 + 1)
                .await
                .expect("too large")
                .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert!(configure(Router::new(), "https://example.org/path").is_err());
    }

    #[tokio::test]
    async fn boundary_masks_errors_and_cancels_stalled_work() {
        let app = Router::new()
            .route(
                "/slow",
                get(|| async { std::future::pending::<()>().await }),
            )
            .route(
                "/bad",
                get(|| async { (StatusCode::BAD_REQUEST, "invalid private field") }),
            )
            .route(
                "/failed",
                get(|| async { ApiError(StatusCode::INTERNAL_SERVER_ERROR, "internal") }),
            )
            .route(
                "/panic",
                get(|| async {
                    panic!("private panic");
                }),
            );
        let app = bounded(app, Duration::from_millis(20))
            .layer(CatchPanicLayer::new())
            .layer(middleware::from_fn(headers));
        for (uri, code) in [
            ("/slow", 408),
            ("/bad", 400),
            ("/failed", 500),
            ("/panic", 500),
        ] {
            let response = app
                .clone()
                .oneshot(request().uri(uri).body(Body::empty()).expect("req"))
                .await
                .expect("response");
            assert_eq!(response.status(), code);
            let bytes = to_bytes(response.into_body(), 1024).await.expect("error");
            let text = std::str::from_utf8(&bytes).expect("text");
            assert!(!text.contains("private") && !text.contains("internal"));
            assert!(text.contains("error"));
        }
    }

    #[tokio::test]
    async fn spoofed_headers_do_not_create_additional_buckets() {
        let app = limit(Router::new().route("/", get(|| async { "ok" })), 60000, 1).expect("quota");
        for (i, ip) in ["192.0.2.5", "192.0.2.6"].into_iter().enumerate() {
            let r = request()
                .header("x-forwarded-for", ip)
                .header("x-real-ip", ip)
                .body(Body::empty())
                .expect("request");
            let proxy = ClientIp(vec![IpAddr::from([192, 0, 2, 3])].into());
            assert_eq!(proxy.extract(&r).expect("ip").to_string(), ip);
            let response = app.clone().oneshot(r).await.expect("response");
            if i == 0 {
                assert_eq!(response.status(), 200);
            } else {
                assert_eq!(response.status(), 429);
                assert!(response.headers().contains_key(header::RETRY_AFTER));
            }
        }
    }
}
