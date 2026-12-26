//! Transactional invalidation across PWQ servers sharing one PostgreSQL writer.
//! Notifications are hints. Clients always fetch authorised, current data.
use crate::auth::Tx;
use sqlx::{PgPool, postgres::PgListener};
use std::{sync::Arc, time::Duration};
use tokio::{sync::broadcast, time::timeout};
use uuid::Uuid;

const CHANNEL: &str = "pwq_changes_v1";

#[derive(Clone, Copy)]
pub(super) enum Change {
    Workspace(Uuid),
    Account(Uuid),
    Resync,
}

impl Change {
    pub(super) fn relevant(self, workspace: Uuid, account: Uuid) -> bool {
        match self {
            Self::Workspace(id) => id == workspace,
            Self::Account(id) => id == account,
            Self::Resync => true,
        }
    }

    fn parse(payload: &str) -> Option<Self> {
        let (scope, value) = payload.split_once(':')?;
        let id = Uuid::parse_str(value).ok()?;
        match scope {
            "w" => Some(Self::Workspace(id)),
            "a" => Some(Self::Account(id)),
            _ => None,
        }
    }
}

// Queue before commit so a crash after commit cannot strand other replicas.
// Only a scope and opaque ID transit PostgreSQL. They never reach the browser.
async fn queue(tx: &mut Tx, scope: &str, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(format!("{scope}:{id}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(super) async fn workspace(tx: &mut Tx, id: Uuid) -> Result<(), sqlx::Error> {
    queue(tx, "w", id).await
}

pub(super) async fn account(tx: &mut Tx, id: Uuid) -> Result<(), sqlx::Error> {
    queue(tx, "a", id).await
}

async fn subscribe(pool: &PgPool) -> Result<PgListener, sqlx::Error> {
    let mut listener = PgListener::connect_with(pool).await?;
    // Re-establish LISTEN ourselves so we can request a refresh after any gap.
    listener.eager_reconnect(false);
    listener.listen(CHANNEL).await?;
    Ok(listener)
}

async fn receive(listener: &mut PgListener, updates: &broadcast::Sender<Change>) {
    // Use a fixed interval even on a busy channel. Unrelated notifications
    // must not keep a demoted or half-connected listener marked healthy.
    let interval = Duration::from_secs(20);
    let mut check = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let sql = format!(
        "{} AND EXISTS (SELECT FROM pg_listening_channels() AS c WHERE c = $1)",
        crate::operations::WRITABLE
    );
    loop {
        tokio::select! {
            biased;
            _ = check.tick() => {
                let ping = sqlx::query_scalar::<_, bool>(&sql)
                    .bind(CHANNEL)
                    .fetch_one(&mut *listener);
                if !matches!(timeout(Duration::from_secs(5), ping).await, Ok(Ok(true))) {
                    break;
                }
            }
            event = listener.try_recv() => {
                let Ok(Some(event)) = event else {
                    break;
                };
                if let Some(change) = Change::parse(event.payload()) {
                    let _ = updates.send(change);
                }
            }
        }
    }
}

pub(super) async fn start(
    pool: &PgPool,
    metrics: Arc<crate::operations::Metrics>,
) -> Result<broadcast::Sender<Change>, sqlx::Error> {
    // Subscribe before the HTTP listener accepts its first connection.
    let mut listener = subscribe(pool).await?;
    metrics.listening(true);
    let (changes, _) = broadcast::channel(256);
    let updates = changes.clone();
    let pool = pool.clone();
    tokio::spawn(async move {
        loop {
            receive(&mut listener, &updates).await;
            metrics.listening(false);
            drop(listener);
            eprintln!("Database change listener interrupted. Reconnecting.");
            let mut delay = 1;
            loop {
                tokio::time::sleep(Duration::from_secs(delay)).await;
                if let Ok(Ok(next)) = timeout(Duration::from_secs(10), subscribe(&pool)).await {
                    listener = next;
                    metrics.listening(true);
                    // LISTEN was re-established first. Subsequent commits are
                    // already queued while clients reread their snapshots.
                    let _ = updates.send(Change::Resync);
                    break;
                }
                delay = (delay * 2).min(15);
            }
        }
    });
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsed_scope_only_wakes_matching_subscriptions() {
        let workspace = Uuid::new_v4();
        let account = Uuid::new_v4();
        let change = Change::parse(&format!("w:{workspace}")).expect("workspace");
        assert!(change.relevant(workspace, account));
        assert!(!change.relevant(account, workspace));
        let change = Change::parse(&format!("a:{account}")).expect("account");
        assert!(change.relevant(workspace, account));
        assert!(!change.relevant(account, workspace));
        assert!(Change::parse("resync").is_none());
        assert!(Change::parse("w:?").is_none());
        assert!(Change::parse(&format!("other:{workspace}")).is_none());
    }
}
