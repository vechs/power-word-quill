//! Replica readiness and opt-in metrics without paths, credentials or user labels.
mod cluster;
use crate::AppState;
use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use quill_config as env;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{
    fmt::Write,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

macro_rules! writable {
    () => {
        "SELECT NOT pg_is_in_recovery() AND current_setting('transaction_read_only') = 'off'"
    };
}
const WRITABLE: &str = writable!();
pub(super) const SUBSCRIBED: &str = concat!(
    writable!(),
    " AND EXISTS (SELECT FROM pg_listening_channels() AS c WHERE c = $1)"
);

// Emit only closed, static vocabularies. Do not interpolate client values,
// database errors, addresses or storage paths into replica health events.
pub(super) fn replica_event(component: &'static str, status: &'static str) {
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "pwq_replica", "component": component, "status": status
        })
    );
}

pub(super) fn drain_delay(raw: Option<&str>) -> Result<Duration, &'static str> {
    raw.unwrap_or("0")
        .parse::<u64>()
        .ok()
        .filter(|seconds| *seconds <= 120)
        .map(Duration::from_secs)
        .ok_or("Set PWQ_DRAIN_SECONDS to a number between 0 and 120")
}

fn connections(raw: Option<&str>) -> Result<u32, &'static str> {
    raw.unwrap_or("16")
        .parse::<u32>()
        .ok()
        .filter(|n| (4..=256).contains(n))
        .ok_or("Set PWQ_DB_MAX_CONNECTIONS to a number between 4 and 256")
}

pub(super) async fn pool(url: &str) -> Result<PgPool, Box<dyn std::error::Error>> {
    let max = connections(env::var("PWQ_DB_MAX_CONNECTIONS").ok().as_deref())?;
    Ok(PgPoolOptions::new()
        .max_connections(max)
        // Replace the ordinary checkout ping. Discard a former writer that is
        // reachable but can no longer authoritatively serve grant checks.
        .test_before_acquire(false)
        .before_acquire(|conn, _| Box::pin(sqlx::query_scalar(WRITABLE).fetch_one(conn)))
        .after_connect(|conn, _| {
            Box::pin(async move {
                if sqlx::query_scalar(WRITABLE).fetch_one(conn).await? {
                    Ok(())
                } else {
                    Err(sqlx::Error::Protocol("Database is read-only".into()))
                }
            })
        })
        .connect(url)
        .await?)
}

// Measure dispatch until the response is returned to Axum, excluding
// response streaming, health checks and static files. Fixed bins avoid
// exposing route names, client addresses or user-controlled labels.
const LATENCY_MS: [u64; 8] = [5, 25, 100, 250, 500, 1000, 2500, 10000];
const REASONS: [&str; 5] = ["drain", "storage", "listener", "database", "schema"];

struct Dispatch<'a> {
    metrics: &'a Metrics,
    start: Instant,
}

impl Drop for Dispatch<'_> {
    fn drop(&mut self) {
        self.metrics.in_flight.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum ReviewFailure {
    Begin,
    Expire,
    Observe,
    Commit,
}

#[derive(Default)]
pub(super) struct Metrics {
    review_failures: [AtomicU64; 4],
    review_success: AtomicU64,
    review_overdue: AtomicU64,
    cluster: std::sync::OnceLock<cluster::Sampler>,
    in_flight: AtomicU64,
    dispatch_us: AtomicU64,
    latency: [AtomicU64; LATENCY_MS.len() + 1],
    unready: [AtomicU64; REASONS.len()],
    last_probe: AtomicUsize,
    listening: AtomicBool,
    reconnects: AtomicU64,
    responses: [AtomicU64; 5],
    media_reads: AtomicU64,
    media_writes: AtomicU64,
    media_read_failures: AtomicU64,
    media_write_failures: AtomicU64,
    purge_failures: AtomicU64,
}

impl Metrics {
    pub(crate) fn review_pass(&self, result: Result<u64, ReviewFailure>) {
        match result {
            Err(stage) => {
                self.review_failures[stage as usize].fetch_add(1, Ordering::Relaxed);
            }
            Ok(age) => {
                self.review_overdue.store(age, Ordering::Relaxed);
                self.review_success.store(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    Ordering::Relaxed,
                );
            }
        }
    }

    fn append_reviews(&self, text: &mut String) {
        text.push_str("# HELP pwq_review_cleanup_failures_total Failed review lease cleanup passes by stage.\n# TYPE pwq_review_cleanup_failures_total counter\n");
        for (stage, value) in ["begin", "expire", "observe", "commit"]
            .iter()
            .zip(&self.review_failures)
        {
            writeln!(
                text,
                "pwq_review_cleanup_failures_total{{stage=\"{stage}\"}} {}",
                value.load(Ordering::Relaxed)
            )
            .expect("format metrics");
        }
        for (name, help, value) in [
            (
                "pwq_review_cleanup_last_success_seconds",
                "Unix time of the last successful review lease cleanup, or zero before the first success.",
                &self.review_success,
            ),
            (
                "pwq_review_oldest_expired_lease_seconds",
                "Age of the oldest expired review lease at the last successful cleanup, in seconds.",
                &self.review_overdue,
            ),
        ] {
            writeln!(
                text,
                "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {}",
                value.load(Ordering::Relaxed)
            )
            .expect("format metrics");
        }
    }

    pub(super) fn listening(&self, on: bool) {
        if self.listening.swap(on, Ordering::Relaxed) == on {
            return;
        }
        if !on {
            self.reconnects.fetch_add(1, Ordering::Relaxed);
            replica_event("listener", "disconnected");
        } else if self.reconnects.load(Ordering::Relaxed) > 0 {
            replica_event("listener", "connected");
        }
    }

    fn probe_result(&self, failure: Option<usize>) -> StatusCode {
        // Zero represents health, otherwise store the reason index plus one.
        // Repeated probes during an outage only increment the counters.
        let result = failure.map_or(0, |i| i + 1);
        if self.last_probe.swap(result, Ordering::Relaxed) != result {
            replica_event("readiness", failure.map_or("ready", |i| REASONS[i]));
        }
        if let Some(reason) = failure {
            self.unready[reason].fetch_add(1, Ordering::Relaxed);
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::NO_CONTENT
        }
    }

    pub(super) fn media_read(&self, success: bool) {
        self.media_reads.fetch_add(1, Ordering::Relaxed);
        if !success {
            Self::media_failure(&self.media_read_failures, "read");
        }
    }

    pub(super) fn media_write(&self, success: bool) {
        self.media_writes.fetch_add(1, Ordering::Relaxed);
        if !success {
            Self::media_failure(&self.media_write_failures, "write");
        }
    }

    pub(super) fn purge_failed(&self) {
        Self::media_failure(&self.purge_failures, "purge");
    }

    pub(crate) fn media_failure(counter: &AtomicU64, operation: &'static str) {
        let count = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        // Sample on powers of two. A storage outage must not fill up logs.
        if count.is_power_of_two() {
            eprintln!(
                "{}",
                serde_json::json!({
                    "event": "pwq_media_failure", "operation": operation, "count": count
                })
            );
        }
    }

    fn append_media(&self, text: &mut String) {
        text.push_str("# HELP pwq_media_chunks_total Attempted recording chunk operations on this replica.\n# TYPE pwq_media_chunks_total counter\n");
        for (operation, count) in [("read", &self.media_reads), ("write", &self.media_writes)] {
            writeln!(
                text,
                "pwq_media_chunks_total{{operation=\"{operation}\"}} {}",
                count.load(Ordering::Relaxed)
            )
            .expect("format metrics");
        }
        text.push_str("# HELP pwq_media_failures_total Failed recording operations on this replica.\n# TYPE pwq_media_failures_total counter\n");
        for (operation, count) in [
            ("read", &self.media_read_failures),
            ("write", &self.media_write_failures),
            ("purge", &self.purge_failures),
        ] {
            writeln!(
                text,
                "pwq_media_failures_total{{operation=\"{operation}\"}} {}",
                count.load(Ordering::Relaxed)
            )
            .expect("format metrics");
        }
    }

    fn begin(&self) -> Dispatch<'_> {
        self.in_flight.fetch_add(1, Ordering::Relaxed);
        Dispatch {
            metrics: self,
            start: Instant::now(),
        }
    }

    fn observe(&self, duration: Duration) {
        let bin = LATENCY_MS.partition_point(|&ms| duration > Duration::from_millis(ms));
        self.latency[bin].fetch_add(1, Ordering::Relaxed);
        self.dispatch_us
            .fetch_add(duration.as_micros() as u64, Ordering::Relaxed);
    }

    fn append_load(&self, text: &mut String) {
        writeln!(
            text,
            "# HELP pwq_api_in_flight API requests waiting for response headers.\n# TYPE pwq_api_in_flight gauge\npwq_api_in_flight {}",
            self.in_flight.load(Ordering::Relaxed)
        )
        .expect("format metrics");
        text.push_str("# HELP pwq_api_dispatch_seconds API dispatch duration through response headers, excluding response streaming.\n# TYPE pwq_api_dispatch_seconds histogram\n");
        let mut count = 0;
        for (i, bin) in self.latency.iter().enumerate() {
            count += bin.load(Ordering::Relaxed);
            let bound = LATENCY_MS
                .get(i)
                .map_or_else(|| "+Inf".to_owned(), |ms| (*ms as f64 / 1000.).to_string());
            writeln!(
                text,
                r#"pwq_api_dispatch_seconds_bucket{{le="{}"}} {}"#,
                bound, count
            )
            .expect("format metrics");
        }
        writeln!(
            text,
            "pwq_api_dispatch_seconds_count {count}\npwq_api_dispatch_seconds_sum {}",
            self.dispatch_us.load(Ordering::Relaxed) as f64 / 1e6
        )
        .expect("format metrics");
        text.push_str("# HELP pwq_readiness_failures_total Failed readiness probes by first observed cause.\n# TYPE pwq_readiness_failures_total counter\n");
        for (reason, count) in REASONS.iter().zip(&self.unready) {
            writeln!(
                text,
                r#"pwq_readiness_failures_total{{reason="{}"}} {}"#,
                reason,
                count.load(Ordering::Relaxed)
            )
            .expect("format metrics");
        }
    }

    pub(super) async fn count(
        State(metrics): State<Arc<Self>>,
        request: Request,
        next: Next,
    ) -> Response {
        let active = request
            .uri()
            .path()
            .strip_prefix(crate::portal::base())
            .is_some_and(|path| path.starts_with("/api/v1/"))
            .then(|| metrics.begin());
        let response = next.run(request).await;
        if let Some(active) = active {
            metrics.observe(active.start.elapsed());
        }
        let class = usize::from(response.status().as_u16()) / 100;
        if let Some(counter) = metrics.responses.get(class - 1) {
            counter.fetch_add(1, Ordering::Relaxed);
        }
        response
    }
}

fn local_failure(state: &AppState) -> Option<usize> {
    if *state.draining.borrow() {
        Some(0)
    } else if !crate::media::probe::ready() {
        Some(1)
    } else if !state.metrics.listening.load(Ordering::Relaxed) {
        Some(2)
    } else {
        None
    }
}

pub(super) async fn ready(State(state): State<AppState>) -> StatusCode {
    let mut failure = local_failure(&state);
    if failure.is_none() {
        // Acquisition checks writability for both new and reused connections.
        let schema =
            tokio::time::timeout(Duration::from_secs(2), crate::schema::ready(&state.pool)).await;
        // A probe started before SIGTERM must not put a draining replica back
        // into rotation when the database finally replies.
        failure = local_failure(&state).or(match schema {
            Ok(Ok(true)) => None,
            Ok(Ok(false)) => Some(4),
            _ => Some(3),
        });
    }
    state.metrics.probe_result(failure)
}

async fn metrics(State(state): State<AppState>) -> impl IntoResponse {
    let mut text = String::new();
    for (name, help, value) in [
        (
            "pwq_media_probe_enabled",
            "Whether this replica checks the shared recording store identity.",
            u64::from(crate::media::probe::enabled()),
        ),
        (
            "pwq_media_probe_up",
            "Whether the enabled recording store check is healthy.",
            u64::from(crate::media::probe::enabled() && crate::media::probe::ready()),
        ),
        (
            "pwq_draining",
            "Whether this replica is withdrawing from traffic.",
            u64::from(*state.draining.borrow()),
        ),
        (
            "pwq_db_max_connections",
            "Connection limit for the local PostgreSQL pool.",
            u64::from(state.pool.options().get_max_connections()),
        ),
        (
            "pwq_db_connections",
            "Open connections in this replica pool.",
            u64::from(state.pool.size()),
        ),
        (
            "pwq_db_idle_connections",
            "Connections available for immediate checkout.",
            state.pool.num_idle() as u64,
        ),
        (
            "pwq_event_subscriptions",
            "Current event subscriptions on this replica.",
            state.changes.receiver_count() as u64,
        ),
        (
            "pwq_event_listener_up",
            "Whether this replica is listening for PostgreSQL changes.",
            u64::from(state.metrics.listening.load(Ordering::Relaxed)),
        ),
    ] {
        writeln!(
            text,
            "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}"
        )
        .expect("format metrics");
    }
    writeln!(
        text,
        "# HELP pwq_event_disconnects_total Interruptions to this replica event subscription.\n# TYPE pwq_event_disconnects_total counter\npwq_event_disconnects_total {}",
        state.metrics.reconnects.load(Ordering::Relaxed)
    )
    .expect("format metrics");
    writeln!(
        text,
        "# HELP pwq_media_probe_failures_total Failed recording store identity checks.\n# TYPE pwq_media_probe_failures_total counter\npwq_media_probe_failures_total {}",
        crate::media::probe::failures()
    )
    .expect("format metrics");
    if let Some(sampler) = state.metrics.cluster.get() {
        sampler.append(&mut text);
    }
    state.metrics.append_load(&mut text);
    state.metrics.append_media(&mut text);
    state.metrics.append_reviews(&mut text);
    text.push_str("# HELP pwq_http_responses_total HTTP response headers returned by status class.\n# TYPE pwq_http_responses_total counter\n");
    for (index, value) in state.metrics.responses.iter().enumerate() {
        writeln!(
            text,
            "pwq_http_responses_total{{class=\"{}xx\"}} {}",
            index + 1,
            value.load(Ordering::Relaxed)
        )
        .expect("format metrics");
    }
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        text,
    )
}

// Deliberately separate from the public router. Operators can scrape a local
// sidecar or use a network-restricted endpoint when explicitly configured.
pub(super) async fn serve(state: AppState) -> io::Result<Option<std::net::SocketAddr>> {
    let interval = cluster::interval(env::var("PWQ_CLUSTER_METRICS_SECONDS").ok().as_deref())?;
    let Some(address) = env::var("PWQ_METRICS_LISTEN").ok() else {
        if interval.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Set PWQ_METRICS_LISTEN before enabling cluster metrics",
            ));
        }
        return Ok(None);
    };
    let listener = tokio::net::TcpListener::bind(address).await?;
    let bound = listener.local_addr()?;
    if let Some(interval) = interval {
        state
            .metrics
            .cluster
            .get_or_init(|| cluster::Sampler::start(&state, interval));
    }
    let app = Router::new()
        .route("/metrics", get(metrics))
        .with_state(state);
    tokio::spawn(async move {
        if axum::serve(listener, app).await.is_err() {
            replica_event("metrics", "stopped");
        }
    });
    Ok(Some(bound))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_is_cumulative_and_cancellation_releases_capacity() {
        let metrics = Metrics::default();
        let dispatch = metrics.begin();
        assert_eq!(metrics.in_flight.load(Ordering::Relaxed), 1);
        drop(dispatch);
        for ms in [0, 5, 6, 10001] {
            metrics.observe(Duration::from_millis(ms));
        }
        let mut output = String::new();
        metrics.append_load(&mut output);
        assert!(output.contains("pwq_api_in_flight 0"));
        assert!(output.contains(r#"pwq_api_dispatch_seconds_bucket{le="0.005"} 2"#));
        assert!(output.contains(r#"pwq_api_dispatch_seconds_bucket{le="0.025"} 3"#));
        assert!(output.contains(r#"pwq_api_dispatch_seconds_bucket{le="+Inf"} 4"#));
        assert!(output.contains("pwq_api_dispatch_seconds_count 4"));
        assert!(output.contains("pwq_api_dispatch_seconds_sum 10.012"));
    }

    #[test]
    fn failed_commits_keep_last_successful_reading() {
        let metrics = Metrics::default();
        metrics.review_pass(Err(ReviewFailure::Begin));
        assert_eq!(metrics.review_success.load(Ordering::Relaxed), 0);
        metrics.review_pass(Ok(16));
        metrics.review_pass(Err(ReviewFailure::Commit));
        let mut text = String::new();
        metrics.append_reviews(&mut text);
        for name in [
            "pwq_review_cleanup_failures_total",
            "pwq_review_cleanup_last_success_seconds",
            "pwq_review_oldest_expired_lease_seconds",
        ] {
            assert_eq!(text.matches(&format!("# HELP {name} ")).count(), 1);
        }
        assert!(text.contains(r#"pwq_review_cleanup_failures_total{stage="commit"} 1"#));
        assert!(text.contains("pwq_review_oldest_expired_lease_seconds 16"));
        assert!(metrics.review_success.load(Ordering::Relaxed) > 0);
        metrics.review_pass(Ok(0));
        assert_eq!(metrics.review_overdue.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn media_counters_distinguish_attempts_and_failures() {
        let metrics = Metrics::default();
        metrics.media_read(true);
        metrics.media_read(false);
        metrics.media_write(true);
        metrics.purge_failed();
        let mut output = String::new();
        metrics.append_media(&mut output);
        assert!(output.contains(r#"pwq_media_chunks_total{operation="read"} 2"#));
        assert!(output.contains(r#"pwq_media_failures_total{operation="read"} 1"#));
        assert!(output.contains(r#"pwq_media_failures_total{operation="write"} 0"#));
        assert!(output.contains(r#"pwq_media_failures_total{operation="purge"} 1"#));
    }

    #[test]
    fn shutdown_delay_is_opt_in_and_bounded() {
        assert_eq!(drain_delay(None), Ok(Duration::ZERO));
        assert_eq!(drain_delay(Some("120")), Ok(Duration::from_secs(120)));
        for invalid in ["", "121", "-1", "invalid"] {
            assert!(drain_delay(Some(invalid)).is_err());
        }
    }

    #[test]
    fn connection_limit_reserves_capacity_beyond_listener() {
        assert_eq!(connections(None), Ok(16));
        assert_eq!(connections(Some("4")), Ok(4));
        assert_eq!(connections(Some("256")), Ok(256));
        for invalid in ["", "0", "1", "3", "257", "invalid"] {
            assert!(connections(Some(invalid)).is_err());
        }
    }
}
