//! Optional, installation-wide gauges on the private listener. Scraping never
//! runs a SQL query and a failed sample never reports stale values as current.
use super::*;
use sqlx::Row;
use tokio::sync::watch;

pub(super) fn interval(raw: Option<&str>) -> io::Result<Option<Duration>> {
    match raw.unwrap_or("0").parse::<u64>() {
        Ok(0) => Ok(None),
        Ok(seconds @ 15..=3600) => Ok(Some(Duration::from_secs(seconds))),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Set PWQ_CLUSTER_METRICS_SECONDS to 0 or 15 through 3600",
        )),
    }
}

struct Sample {
    start: Instant,
    gauges: String,
}

pub(super) struct Sampler {
    latest: watch::Receiver<Option<Sample>>,
    interval: Duration,
}

impl Sampler {
    pub(super) fn start(state: &AppState, interval: Duration) -> Self {
        let (send, latest) = watch::channel(None);
        let pool = state.pool.clone();
        let mut drain = state.draining.clone();
        tokio::spawn(async move {
            let mut healthy = true;
            while !*drain.borrow() {
                let start = Instant::now();
                let next = tokio::time::timeout(Duration::from_secs(3), collect(&pool))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .map(|gauges| Sample { start, gauges });
                if next.is_some() != healthy {
                    healthy = next.is_some();
                    replica_event("sampler", if healthy { "available" } else { "unavailable" });
                }
                if send.send(next).is_err() {
                    break;
                }
                tokio::select! {
                    _=drain.changed()=>break,
                    _=tokio::time::sleep(interval)=>{}
                }
            }
        });
        Self { latest, interval }
    }

    pub(super) fn append(&self, output: &mut String) {
        let sample = self.latest.borrow();
        let fresh = sample
            .as_ref()
            .filter(|s| s.start.elapsed() <= self.interval + Duration::from_secs(6));
        writeln!(
            output,
            "# HELP pwq_cluster_sample_up Whether a fresh snapshot of shared state is available.\n# TYPE pwq_cluster_sample_up gauge\npwq_cluster_sample_up {}",
            u8::from(fresh.is_some())
        )
        .expect("format metrics");
        if let Some(sample) = fresh {
            writeln!(
                output,
                "# HELP pwq_cluster_sample_age_seconds Time since the current shared snapshot began.\n# TYPE pwq_cluster_sample_age_seconds gauge\npwq_cluster_sample_age_seconds {}",
                sample.start.elapsed().as_secs()
            )
            .expect("format metrics");
            output.push_str(&sample.gauges);
        }
    }
}

async fn collect(pool: &PgPool) -> Result<String, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '1500ms'")
        .execute(&mut *tx)
        .await?;
    let row = sqlx::query(include_str!("cluster.sql"))
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    let mut output = String::new();
    for (name, help, label, prefix, columns) in [
        (
            "workspaces",
            "Workspaces by effective recording limit pressure.",
            "pressure",
            "",
            &["unlimited", "normal", "high", "full"][..],
        ),
        (
            "jobs",
            "Outstanding inference jobs by scheduling and lease state.",
            "state",
            "",
            &["queued", "scheduled", "running", "expired"],
        ),
        (
            "intelligence_runs",
            "Outstanding campaign intelligence runs by queue, lease and deadline state.",
            "state",
            "intelligence_",
            &["queued", "running", "expired", "overdue"],
        ),
        (
            "intelligence_leases",
            "Live campaign intelligence leases by worker pool, including sponsorship in managed.",
            "pool",
            "intelligence_",
            &["workspace", "managed"],
        ),
    ] {
        writeln!(
            output,
            "# HELP pwq_cluster_{name} {help}\n# TYPE pwq_cluster_{name} gauge"
        )
        .expect("format metrics");
        for column in columns {
            let value: i64 = row.try_get(format!("{prefix}{column}").as_str())?;
            writeln!(output, "pwq_cluster_{name}{{{label}=\"{column}\"}} {value}")
                .expect("format metrics");
        }
    }
    for (name, help) in [
        (
            "received_bytes",
            "Recording bytes received including retired uploads.",
        ),
        (
            "reserved_bytes",
            "Logical recording bytes charged including unfinished reservations.",
        ),
        (
            "pending_uploads",
            "Unfinished recording uploads excluding retired uploads.",
        ),
        (
            "stale_uploads",
            "Incomplete uploads idle for seven days without recent staged activity.",
        ),
        (
            "stale_staged_chunks",
            "Uncommitted staged chunks idle for seven days.",
        ),
        (
            "pending_deletions",
            "Recording chunks awaiting durable deletion after campaign removal.",
        ),
        (
            "oldest_queue_seconds",
            "Time since the oldest due inference job became eligible.",
        ),
        (
            "intelligence_oldest_queue_seconds",
            "Wait since the oldest pending campaign intelligence step entered the queue.",
        ),
        ("workers_registered", "Workers with active credentials."),
        (
            "workers_recent",
            "Registered workers seen in five minutes or holding a live lease.",
        ),
    ] {
        let value: i64 = row.try_get(name)?;
        writeln!(
            output,
            "# HELP pwq_cluster_{name} {help}\n# TYPE pwq_cluster_{name} gauge\npwq_cluster_{name} {value}"
        )
        .expect("format metrics");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_sampling_is_explicit() {
        assert_eq!(interval(None).expect("default"), None);
        assert_eq!(interval(Some("0")).expect("disabled"), None);
        assert_eq!(
            interval(Some("15")).expect("minimum"),
            Some(Duration::from_secs(15))
        );
        for bad in ["14", "3601", "-1", "unknown", ""] {
            assert!(interval(Some(bad)).is_err());
        }
    }

    #[test]
    fn suppress_expired_readings() {
        let (send, latest) = watch::channel(Some(Sample {
            start: Instant::now() - Duration::from_secs(30),
            gauges: "stale".into(),
        }));
        let sampler = Sampler {
            latest,
            interval: Duration::from_secs(15),
        };
        let mut output = String::new();
        sampler.append(&mut output);
        assert!(output.contains("pwq_cluster_sample_up 0"));
        assert!(!output.contains("stale"));
        assert!(send.send(None).is_ok());
        output.clear();
        sampler.append(&mut output);
        assert!(output.contains("pwq_cluster_sample_up 0"));
    }
}
