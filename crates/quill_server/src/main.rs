//! Headless Power Word Quill server. The desktop archive remains independent.
mod annotations;
mod auth;
mod changes;
mod collections;
mod compatibility;
mod demo;
mod entitlements;
mod extensions;
mod library;
mod mail;
mod material_protocol;
mod materials;
mod media;
mod operations;
mod operator;
mod plugins;
mod portal;
mod relay;
mod replication;
mod restore;
mod schema;
mod search;
mod security;
mod wizard;
mod wizard_mcp;

use auth::User;
use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket, close_code},
    },
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use quill_config as env;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    sync::{Semaphore, broadcast, watch},
    time::timeout,
};
use tower_http::services::ServeDir;
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    pool: PgPool,
    changes: broadcast::Sender<changes::Change>,
    login: Arc<Semaphore>,
    public_handouts: bool,
    mail: Option<Arc<mail::Mailer>>,
    factor_key: Option<Arc<ring::aead::LessSafeKey>>,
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
            sqlx::Error::Database(e)
                if e.code().as_deref() == Some("P0001")
                    && e.message() == "Resource policy unavailable" =>
            {
                ApiError(
                    StatusCode::CONFLICT,
                    "Refresh your account allowances before adding resources",
                )
            }
            sqlx::Error::Database(e)
                if e.code().as_deref() == Some("P0001")
                    && e.message() == "Owned campaign allowance exhausted" =>
            {
                ApiError(StatusCode::CONFLICT, "Owned campaign allowance exhausted")
            }
            sqlx::Error::Database(e)
                if e.code().as_deref() == Some("P0001")
                    && e.message() == "Storage allowance exhausted" =>
            {
                ApiError(StatusCode::CONFLICT, "Storage allowance exhausted")
            }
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
        let mut response = (self.0, Json(json!({"error":self.1}))).into_response();
        response.extensions_mut().insert(security::PublicError);
        response
    }
}

async fn app_logo() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "image/svg+xml")],
        include_str!("../web/power-word-quill.svg"),
    )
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
        let Ok(account) = auth::subscription_account(&state.pool, &token, wid).await else {
            break;
        };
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
                    Ok(change) if !change.relevant(wid, account)=>continue,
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
        if changed {
            // One hint asks the client to fetch a complete, current snapshot.
            // Use a fixed window, so steady traffic cannot delay it forever.
            // Re-subscribe BEFORE checking authorisation and sending. Changes
            // arriving during either operation will trigger a subsequent hint.
            tokio::time::sleep(Duration::from_millis(50)).await;
            changes = changes.resubscribe();
        }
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
    (
        23,
        include_str!("../migrations/0023_workspace_recording_default.sql"),
    ),
    (
        24,
        include_str!("../migrations/0024_invitation_management.sql"),
    ),
    (25, include_str!("../migrations/0025_account_activity.sql")),
    (26, include_str!("../migrations/0026_review_presence.sql")),
    (27, include_str!("../migrations/0027_joint_reviews.sql")),
    (28, include_str!("../migrations/0028_job_submissions.sql")),
    (29, include_str!("../migrations/0029_discussion_emoji.sql")),
    (30, include_str!("../migrations/0030_account_settings.sql")),
    (31, include_str!("../migrations/0031_campaigns.sql")),
    (32, include_str!("../migrations/0032_players.sql")),
    (33, include_str!("../migrations/0033_collections.sql")),
    (34, include_str!("../migrations/0034_searches.sql")),
    (35, include_str!("../migrations/0035_annotations.sql")),
    (36, include_str!("../migrations/0036_search_context.sql")),
    (37, include_str!("../migrations/0037_diarisation.sql")),
    (38, include_str!("../migrations/0038_intelligence.sql")),
    (39, include_str!("../migrations/0039_review_lifecycle.sql")),
    (40, include_str!("../migrations/0040_invitation_links.sql")),
    (
        41,
        include_str!("../migrations/0041_browser_preferences.sql"),
    ),
    (42, include_str!("../migrations/0042_invitation_email.sql")),
    (43, include_str!("../migrations/0043_foundry_relay.sql")),
    (44, include_str!("../migrations/0044_budgets.sql")),
    (45, include_str!("../migrations/0045_wizard.sql")),
    (46, include_str!("../migrations/0046_wizard_mcp.sql")),
    (47, include_str!("../migrations/0047_entitlements.sql")),
    (48, include_str!("../migrations/0048_replication.sql")),
    (49, include_str!("../migrations/0049_document_search.sql")),
    (50, include_str!("../migrations/0050_account_recovery.sql")),
    (51, include_str!("../migrations/0051_guests.sql")),
    (52, include_str!("../migrations/0052_evidence.sql")),
    (53, include_str!("../migrations/0053_private_relations.sql")),
    (55, include_str!("../migrations/0055_room_rolls.sql")),
    (58, include_str!("../migrations/0058_extensions.sql")),
    (59, include_str!("../migrations/0059_public_handouts.sql")),
    (60, include_str!("../migrations/0060_integrity.sql")),
    (61, include_str!("../migrations/0061_private_matching.sql")),
    (62, include_str!("../migrations/0062_personal_views.sql")),
    (63, include_str!("../migrations/0063_search_delta.sql")),
    (64, include_str!("../migrations/0064_reference_order.sql")),
    (65, include_str!("../migrations/0065_private_atlas.sql")),
    (66, include_str!("../migrations/0066_speaker_bindings.sql")),
    (67, include_str!("../migrations/0067_owner_gm.sql")),
    (68, include_str!("../migrations/0068_native_wizard.sql")),
    (69, include_str!("../migrations/0069_wizard_citations.sql")),
    (
        70,
        include_str!("../migrations/0070_read_only_tabletop.sql"),
    ),
    (
        71,
        include_str!("../migrations/0071_recording_overview.sql"),
    ),
    (72, include_str!("../migrations/0072_campaign_library.sql")),
    (73, include_str!("../migrations/0073_action_rules.sql")),
    (74, include_str!("../migrations/0074_pf2e_mechanics.sql")),
    (
        75,
        include_str!("../migrations/0075_monster_collections.sql"),
    ),
    (76, include_str!("../migrations/0076_wizard_artwork.sql")),
    (
        77,
        include_str!("../migrations/0077_campaign_player_levels.sql"),
    ),
    (78, include_str!("../migrations/0078_game_content.sql")),
    (79, include_str!("../migrations/0079_game_notices.sql")),
    (
        80,
        include_str!("../migrations/0080_campaign_transfers.sql"),
    ),
    (81, include_str!("../migrations/0081_owner_is_gm.sql")),
    (82, include_str!("../migrations/0082_native_sync.sql")),
    (83, include_str!("../migrations/0083_policy.sql")),
    (84, include_str!("../migrations/0084_plugins.sql")),
    (85, include_str!("../migrations/0085_gateway.sql")),
    (86, include_str!("../migrations/0086_backups.sql")),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), ["--help" | "-h"]) {
        println!("{}", operator::HELP);
        return Ok(());
    }
    env::init("server")?;
    if args == ["--print-config"] {
        println!("{}", env::report("server"));
        return Ok(());
    }
    if args == ["--check-config"] {
        check_configuration()?;
        println!(
            "Server configuration valid. Database, network and first-run account state were not probed."
        );
        return Ok(());
    }
    // The standalone tour exposes no account, media or administration routes.
    // Select it explicitly, before any database or storage initialisation.
    if matches!(args.as_slice(), ["--demo-only"]) {
        let base = portal::configure_base("/demo")?;
        let app = demo::routes(portal::Portal::configured()?.as_ref(), base)
            .route("/health", get(|| async { StatusCode::NO_CONTENT }))
            .route("/ready", get(|| async { StatusCode::NO_CONTENT }));
        axum::serve(
            listen().await?,
            security::protect(app)?.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(shutdown())
        .await?;
        return Ok(());
    }
    let database = env::var("PWQ_DATABASE_URL")
        .map_err(|_| "Set PWQ_DATABASE_URL to a PostgreSQL connection string")?;
    let pool = operations::pool(&database).await?;
    if matches!(args.as_slice(), ["--dashboard"]) {
        return operator::dashboard::serve(pool).await;
    }
    if !args.is_empty() {
        return operator::run(&pool, &args).await;
    }
    let base = portal::configure_base("")?;
    let portal = portal::Portal::configured()?;
    let mail = mail::Mailer::configured()?.map(Arc::new);
    auth::hints::validate()?;
    relay::configure()?;
    wizard::configure()?;
    extensions::configure()?;
    let public_handouts = materials::public::configured()?;
    schema::prepare(&pool, true).await?;
    entitlements::configure(&pool).await?;
    media::configure().map_err(|e| e.1)?;
    media::probe::configure(&pool, true)
        .await
        .map_err(|e| e.1)?;
    let metrics = Arc::new(operations::Metrics::default());
    media::schedule_reviews(pool.clone(), Arc::clone(&metrics));
    media::schedule_purge(pool.clone(), Arc::clone(&metrics));
    let drain = operations::drain_delay(env::var("PWQ_DRAIN_SECONDS").ok().as_deref())?;
    let (stop, draining) = watch::channel(false);
    plugins::start(&pool, draining.clone()).await?;
    let state = AppState {
        draining,
        changes: changes::start(&pool, Arc::clone(&metrics)).await?,
        metrics: Arc::clone(&metrics),
        pool,
        login: Arc::new(Semaphore::new(4)),
        public_handouts,
        mail,
        factor_key: auth::factor_key()?,
    };
    let api = Router::new()
        .merge(auth::routes()?)
        .merge(relay::routes())
        .merge(extensions::routes())
        .merge(plugins::routes())
        .merge(wizard::routes())
        .merge(wizard_mcp::routes())
        .merge(materials::routes())
        .merge(annotations::routes())
        .merge(search::routes())
        .merge(collections::routes())
        .route("/compatibility.json", get(compatibility::read))
        .route("/capabilities", get(entitlements::read))
        .route("/events", get(events))
        .layer(DefaultBodyLimit::max(256 * 1024))
        .merge(replication::routes())
        .merge(library::routes())
        .merge(media::routes())
        .layer(
            tower_http::set_header::SetResponseHeaderLayer::if_not_present(
                header::HeaderName::from_static("pwq-api-versions"),
                header::HeaderValue::from_str(&compatibility::api_header())?,
            ),
        );
    let mut app = Router::new()
        .merge(materials::public::routes(public_handouts)?)
        .route("/compatibility.json", get(compatibility::read))
        .route("/power-word-quill.svg", get(app_logo))
        .route(
            "/invitation-tabs.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/invitation-tabs.js"),
                )
            }),
        )
        .route(
            "/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    concat!(
                        "const pwqMessages = ",
                        include_str!("../web/messages.json"),
                        ";\n",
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
                        include_str!("../web/players.js"),
                        include_str!("../web/collections.js"),
                        include_str!("../web/transfers.js"),
                        include_str!("../web/turns.js"),
                        include_str!("../web/knowledge.js"),
                        include_str!("../web/emoji.js"),
                        include_str!("../web/annotations.js"),
                        ";\n",
                        include_str!("../web/search.js"),
                        ";\n",
                        include_str!("../web/intelligence.js"),
                        ";\n",
                        include_str!("../web/foundry.js"),
                        ";\n",
                        include_str!("../web/home.js"),
                        ";\n",
                        include_str!("../web/invitations.js"),
                        ";\n",
                        include_str!("../web/app.js"),
                    ),
                )
            }),
        )
        .route(
            "/style.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css")],
                    concat!(
                        include_str!("../web/style.css"),
                        include_str!("../web/controls.css")
                    ),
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
            "/microphone-io.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript")],
                    include_str!("../web/microphone-io.js"),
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
        .nest("/api/v1", api)
        .merge(plugins::payments());
    // Serve only the bundled sign-in artwork. Provider discovery supplies keys, never URLs.
    for (path, svg) in [
        ("/login-google.svg", include_str!("../web/login-google.svg")),
        (
            "/login-discord.svg",
            include_str!("../web/login-discord.svg"),
        ),
        (
            "/login-facebook.svg",
            include_str!("../web/login-facebook.svg"),
        ),
        ("/login-oidc.svg", include_str!("../web/login-oidc.svg")),
        ("/login-qr.svg", include_str!("../web/login-qr.svg")),
    ] {
        app = app.route(
            path,
            get(move || async move { ([(header::CONTENT_TYPE, "image/svg+xml")], svg) }),
        );
    }
    if let Ok(dir) = env::var("PWQ_EDITOR_DIR") {
        app = app.nest_service("/editor", ServeDir::new(dir));
    }
    if !base.is_empty() {
        app = Router::new().nest(base, app);
    }
    app = app
        .merge(portal::page(portal.as_ref(), base, false))
        .route("/ready", get(operations::ready))
        .route("/health", get(|| async { StatusCode::NO_CONTENT }));
    if env::var("PWQ_DEMO").as_deref() == Ok("1") {
        app = app.merge(demo::routes(portal.as_ref(), &format!("{base}/demo")));
    }
    if std::env::var_os("PWQ_CONFIG_FILE").is_some_and(|path| !path.is_empty()) {
        tokio::spawn(async {
            let mut failed = false;
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let rejected =
                    !matches!(tokio::task::spawn_blocking(env::reload).await, Ok(Ok(())));
                if rejected && !failed {
                    eprintln!("Configuration reload rejected. Keeping previous settings.");
                }
                failed = rejected;
            }
        });
    }
    let monitor = operations::serve(state.clone()).await?;
    let (extension_pool, draining) = (state.pool.clone(), state.draining.clone());
    let app = app
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(
            metrics,
            operations::Metrics::count,
        ));
    let app = security::protect(app)?;
    let listener = listen().await?;
    let deliveries = extensions::start(extension_pool, draining);
    if let Some(addr) = monitor {
        println!("Metrics listening on {addr}");
    }
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown().await;
        // Fail readiness and ask sockets to reconnect before the proxy
        // stops routing requests here. Finish accepted HTTP work normally.
        stop.send_replace(true);
        operations::replica_event("lifecycle", "draining");
        if !drain.is_zero() {
            tokio::time::sleep(drain).await;
        }
    })
    .await?;
    if let Some(task) = deliveries {
        // Let a claimed request record its receipt before the runtime exits.
        let _ = timeout(Duration::from_secs(6), task).await;
    }
    operations::replica_event("lifecycle", "stopped");
    Ok(())
}

async fn listen() -> io::Result<tokio::net::TcpListener> {
    let addr = env::var("PWQ_LISTEN").unwrap_or_else(|_| "127.0.0.1:8700".into());
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("Power Word Quill listening on {}", listener.local_addr()?);
    Ok(listener)
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _=term.recv()=>return, _=tokio::signal::ctrl_c()=>return }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn check_configuration() -> Result<(), Box<dyn std::error::Error>> {
    let database = env::var("PWQ_DATABASE_URL").map_err(|_| "Set PWQ_DATABASE_URL")?;
    database
        .parse::<sqlx::postgres::PgConnectOptions>()
        .map_err(|_| "Invalid PWQ_DATABASE_URL")?;
    portal::configure_base("")?;
    let _router = security::protect(Router::new())?;
    security::trusted_proxies()?;
    operator::dashboard::configured_pools()?;
    if let Ok(addr) = env::var("PWQ_OPERATOR_BIND")
        && !addr.parse::<std::net::SocketAddr>()?.ip().is_loopback()
    {
        return Err("PWQ_OPERATOR_BIND must use loopback".into());
    }
    if let Ok(digest) = env::var("PWQ_OPERATOR_KEY_SHA256")
        && (digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err("Invalid PWQ_OPERATOR_KEY_SHA256".into());
    }
    if let Ok(issuer) = env::var("PWQ_OIDC_ISSUER")
        && !url::Url::parse(&issuer).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        })
    {
        return Err("Invalid PWQ_OIDC_ISSUER".into());
    }
    if let Ok(token) = env::var("PWQ_MANAGED_WORKER_TOKEN")
        && (token.len() < 39
            || !token.starts_with("worker_")
            || env::var("PWQ_INFERENCE_REGION").is_err())
    {
        return Err("Check PWQ_MANAGED_WORKER_TOKEN and PWQ_INFERENCE_REGION".into());
    }
    let _mailer = mail::Mailer::configured()?;
    let _key = auth::factor_key()?;
    auth::hints::validate()?;
    relay::configure()?;
    extensions::configure()?;
    plugins::check()?;
    let set = |name: &str| env::var(name).is_ok_and(|v| !v.is_empty());
    if let Ok(pass) = env::var("PWQ_ADMIN_PASSWORD")
        && !pass.is_empty()
        && !(12..=512).contains(&pass.len())
    {
        return Err("PWQ_ADMIN_PASSWORD requires 12–512 bytes".into());
    }
    for provider in ["DISCORD", "GOOGLE", "FACEBOOK", "OIDC"] {
        let id = set(&format!("PWQ_{provider}_CLIENT_ID"));
        let secret = set(&format!("PWQ_{provider}_CLIENT_SECRET"));
        if id != secret
            || id && (!set("PWQ_PUBLIC_ORIGIN") || provider == "OIDC" && !set("PWQ_OIDC_ISSUER"))
        {
            return Err(
                format!("Check PWQ_{provider} credentials, issuer and PWQ_PUBLIC_ORIGIN").into(),
            );
        }
    }
    if env::var_os("PWQ_S3_BUCKET").is_some() {
        media::configure().map_err(|_| "Check S3 configuration")?;
    }
    Ok(())
}
