//! Headless Power Word Quill server. The desktop archive remains independent.
mod auth;
mod changes;
mod library;
mod material_protocol;
mod materials;
mod media;
mod operations;
mod restore;
mod schema;

use auth::User;
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket, close_code},
    },
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{env, io, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, broadcast, watch},
    time::timeout,
};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    changes: broadcast::Sender<changes::Change>,
    login: Arc<Semaphore>,
    metrics: Arc<operations::Metrics>,
    draining: watch::Receiver<bool>,
}

#[derive(Debug)]
struct ApiError(StatusCode, &'static str);
type ApiResult<T> = Result<T, ApiError>;
const INVALID: ApiError = ApiError(StatusCode::BAD_REQUEST, "Invalid request");
const MISSING: ApiError = ApiError(StatusCode::NOT_FOUND, "Not found");
const DENIED: ApiError = ApiError(StatusCode::FORBIDDEN, "Access denied");
const UNAUTH: ApiError = ApiError(StatusCode::UNAUTHORIZED, "Sign in again");
impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::RowNotFound => MISSING,
            sqlx::Error::Database(e) if e.is_unique_violation() => {
                ApiError(StatusCode::CONFLICT, "Already exists")
            }
            _ => ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Database operation failed",
            ),
        }
    }
}
impl From<io::Error> for ApiError {
    fn from(_: io::Error) -> Self {
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Storage operation failed",
        )
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}

async fn events(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    if *state.draining.borrow() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    ws.max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |mut socket| async move {
            let mut draining = state.draining.clone();
            tokio::select! {
                _ = watch(&mut socket, state) => {}
                _ = draining.changed() => {
                    let restart = Message::Close(Some(CloseFrame {
                        code: close_code::RESTART,
                        reason: "Reconnecting".into(),
                    }));
                    let _ = timeout(Duration::from_secs(2), socket.send(restart)).await;
                }
            }
        })
}
async fn watch(socket: &mut WebSocket, state: AppState) {
    #[derive(serde::Deserialize)]
    struct Subscribe {
        token: String,
        wid: Uuid,
    }
    let Ok(Some(Ok(Message::Text(data)))) = timeout(Duration::from_secs(5), socket.recv()).await
    else {
        return;
    };
    let Ok(Subscribe { token, wid }) = serde_json::from_str(&data) else {
        return;
    };
    let mut changes = state.changes.subscribe();
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    ping.tick().await;
    let mut last_pong = tokio::time::Instant::now();
    let mut changed = true;
    loop {
        let Ok(user) = auth::authenticate(&state.pool, &token).await else {
            break;
        };
        if auth::membership(&state.pool, user.id, wid).await.is_err() {
            break;
        }
        let message = if changed {
            Message::Text(r#"{"type":"changed"}"#.into())
        } else {
            Message::Ping(Default::default())
        };
        if !matches!(
            timeout(Duration::from_secs(5), socket.send(message)).await,
            Ok(Ok(()))
        ) {
            break;
        }
        changed = loop {
            tokio::select! {
                _=ping.tick()=>{if last_pong.elapsed()>Duration::from_secs(60){return;} break false;},
                update=changes.recv()=>match update{
                    Ok(change) if !change.relevant(wid, user.id)=>continue,
                    Err(broadcast::error::RecvError::Closed)=>return,
                    _=>break true,
                },
                incoming=socket.recv()=>match incoming {
                    Some(Ok(Message::Pong(_)))=>last_pong=tokio::time::Instant::now(),
                    Some(Ok(Message::Ping(_)))=>continue,
                    _=>return,
                }
            }
        };
    }
    let _ = socket.send(Message::Close(None)).await;
}

const MIGRATIONS: &[(i32, &str)] = &[
    (1, include_str!("../migrations/0001_library.sql")),
    (2, include_str!("../migrations/0002_media.sql")),
    (3, include_str!("../migrations/0003_playback.sql")),
    (4, include_str!("../migrations/0004_consistency.sql")),
    (5, include_str!("../migrations/0005_signin.sql")),
    (6, include_str!("../migrations/0006_discussion.sql")),
    (7, include_str!("../migrations/0007_departures.sql")),
    (9, include_str!("../migrations/0009_speech.sql")),
    (10, include_str!("../migrations/0010_material_dates.sql")),
    (11, include_str!("../migrations/0011_job_plans.sql")),
    (12, include_str!("../migrations/0012_job_progress.sql")),
    (13, include_str!("../migrations/0013_administration.sql")),
    (14, include_str!("../migrations/0014_recording_limits.sql")),
    (15, include_str!("../migrations/0015_oidc_suggestions.sql")),
    (16, include_str!("../migrations/0016_material_review.sql")),
    (17, include_str!("../migrations/0017_discussion_alerts.sql")),
    (18, include_str!("../migrations/0018_campaign_access.sql")),
    (19, include_str!("../migrations/0019_invitation_scope.sql")),
    (20, include_str!("../migrations/0020_media_probe.sql")),
    (21, include_str!("../migrations/0021_microphone_rooms.sql")),
    (22, include_str!("../migrations/0022_microphone_clocks.sql")),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let database = env::var("PWQ_DATABASE_URL")
        .map_err(|_| "Set PWQ_DATABASE_URL to a PostgreSQL connection string")?;
    let pool = operations::pool(&database).await?;
    if let Some(arg) = env::args().nth(1) {
        if arg == "--expired-grants" && env::args().len() == 2 {
            return auth::expired(&pool, None).await;
        }
        if arg == "--usage-report" && env::args().len() == 2 {
            return media::quota::report(&pool).await;
        }
        if arg == "--check-schema" && env::args().len() == 2 {
            return schema::check(&pool).await;
        }
        if matches!(
            arg.as_str(),
            "--migrate-only"
                | "--invalidate-restored-credentials"
                | "--provision-workspace"
                | "--prune-expired-grants"
        ) {
            if env::args().len() != 4 || env::args().nth(2).as_deref() != Some("--confirm-database")
            {
                return Err("Expected --confirm-database DATABASE".into());
            }
            let name = env::args().nth(3).ok_or("Specify database name")?;
            if arg == "--prune-expired-grants" {
                return auth::expired(&pool, Some(&name)).await;
            }
            if arg == "--provision-workspace" {
                return auth::provision(&pool, &name).await;
            }
            if arg == "--invalidate-restored-credentials" {
                return restore::invalidate(&pool, &name).await;
            }
            schema::migrate(&pool, Some(&name)).await?;
            return schema::check(&pool).await;
        }
        if arg == "--set-recording-limit" && env::args().len() == 4 {
            return media::quota::operator(
                &pool,
                &env::args().nth(2).ok_or("Specify workspace ID")?,
                &env::args().nth(3).ok_or("Specify bytes or unlimited")?,
            )
            .await;
        }
        if arg == "--reset-password" && env::args().len() == 3 {
            return auth::recover(&pool, &env::args().nth(2).ok_or("Specify the username")?).await;
        }
        if arg == "--init-media-probe" && env::args().len() == 2 {
            media::configure().map_err(|e| e.1)?;
            schema::migrate(&pool, None).await?;
            media::probe::initialize(&pool).await.map_err(|_|"Shared media check failed. Verify the original S3 bucket, its permissions and the database backup.")?;
            println!("Shared media identity verified.");
            return Ok(());
        }
        if !matches!(arg.as_str(), "--audit-media" | "--clean-media") || env::args().len() != 2 {
            return Err("Expected --init-media-probe, --audit-media, --clean-media, --reset-password USER or --set-recording-limit WORKSPACE BYTES".into());
        }
        media::configure().map_err(|e| e.1)?;
        media::probe::configure(&pool, false)
            .await
            .map_err(|e| e.1)?;
        media::maintain(&pool, arg == "--clean-media")
            .await
            .map_err(|e| e.1)?;
        return Ok(());
    }
    auth::hints::validate()?;
    schema::migrate(&pool, None).await?;
    auth::bootstrap(&pool).await.map_err(|e| e.1)?;
    media::configure().map_err(|e| e.1)?;
    media::probe::configure(&pool, true)
        .await
        .map_err(|e| e.1)?;
    let metrics = Arc::new(operations::Metrics::default());
    media::schedule_purge(pool.clone(), Arc::clone(&metrics));
    let drain = operations::drain_delay(env::var("PWQ_DRAIN_SECONDS").ok().as_deref())?;
    let (stop, draining) = watch::channel(false);
    let state = AppState {
        draining,
        changes: changes::start(&pool, Arc::clone(&metrics)).await?,
        metrics: Arc::clone(&metrics),
        pool,
        login: Arc::new(Semaphore::new(4)),
    };
    let api = Router::new()
        .merge(auth::routes())
        .merge(materials::routes())
        .route("/events", get(events))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .merge(library::routes())
        .merge(media::routes());
    let mut app = Router::new()
        .route("/ready", get(operations::ready))
        .route("/health", get(|| async { StatusCode::NO_CONTENT }))
        .route(
            "/",
            get(|| async { Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/app.js"),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    include_str!("../web/style.css"),
                )
            }),
        )
        .route(
            "/microphone.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/microphone.js"),
                )
            }),
        )
        .route(
            "/pcm.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/pcm.js"),
                )
            }),
        )
        .nest("/api/v1", api);
    if let Ok(dir) = env::var("PWQ_EDITOR_DIR") {
        app = app.nest_service("/editor", ServeDir::new(dir));
    }
    let monitor = operations::serve(state.clone()).await?;
    let app=app.with_state(state)
        .layer(axum::middleware::from_fn_with_state(metrics, operations::Metrics::count))
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL,HeaderValue::from_static("no-store")))
        .layer(SetResponseHeaderLayer::overriding(header::X_CONTENT_TYPE_OPTIONS,HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::overriding(header::REFERRER_POLICY,HeaderValue::from_static("no-referrer")))
        .layer(SetResponseHeaderLayer::overriding(header::CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self' wss: ws:; frame-ancestors 'none'; object-src 'none'; form-action 'self'; base-uri 'none'")));
    let addr = env::var("PWQ_LISTEN").unwrap_or_else(|_| "127.0.0.1:8700".into());
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Power Word Quill listening on {}", listener.local_addr()?);
    if let Some(addr) = monitor {
        println!("Metrics listening on {addr}");
    }
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown().await;
            // Fail readiness and ask sockets to reconnect before the proxy
            // stops routing requests here. Finish accepted HTTP work normally.
            stop.send_replace(true);
            if !drain.is_zero() {
                tokio::time::sleep(drain).await;
            }
        })
        .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _=term.recv()=>return, _=tokio::signal::ctrl_c()=>return }
    }
    let _ = tokio::signal::ctrl_c().await;
}
