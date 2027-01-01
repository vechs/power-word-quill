//! One-shot commands never start network listeners. Passwords and provisioning
//! requests use private stdin. Unknown flags and values are never echoed.
pub(super) mod dashboard;
mod intelligence;
use crate::{auth, media, restore, schema};
use sqlx::PgPool;

pub(super) const HELP: &str = "\
Usage
  quill_server                             Start the HTTP service
  quill_server --demo-only                 Serve /demo without a database or accounts
  quill_server --help                      Show this help without a database
  --dashboard                              Run the separate loopback operator dashboard

Read-only checks
  --check-config                           Validate settings offline
  --print-config                           Print redacted settings and sources
  --check-schema                           Print current and pending versions
  --intelligence-plan ACCOUNT              Check managed allowance and UTC monthly usage
  --usage-report                           Print private workspace storage counts
  --expired-grants                         Preview expired sign-in metadata
  --audit-media                            Verify recording objects and manifests

Database and media maintenance
  --migrate-only --confirm-database NAME
  --set-intelligence-plan ACCOUNT --if-current REVISION --confirm-database NAME < PRIVATE_JSON
  --retire-intelligence-plan ACCOUNT --if-current REVISION --confirm-database NAME
  --provision-workspace --confirm-database NAME < PRIVATE_JSON
  --prune-expired-grants --confirm-database NAME
  --invalidate-restored-credentials --confirm-database NAME
  --reset-password USER < PRIVATE_PASSWORD_FILE
  --set-recording-limit WORKSPACE LIMIT [--if-current LIMIT]
  --set-default-recording-limit LIMIT --if-current LIMIT --confirm-database NAME
  --init-media-probe                       Bind a shared recording store
  --clean-media                            Apply offline recording cleanup

Set PWQ_DATABASE_URL to the writer. LIMIT is bytes or unlimited.
Check the deployment and recovery guides before changing data.
Never put passwords or database credentials in command arguments.";

pub(super) async fn run(pool: &PgPool, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    match args {
        ["--intelligence-plan", account] => intelligence::check(pool, account).await,
        [
            "--set-intelligence-plan",
            account,
            "--if-current",
            prior,
            "--confirm-database",
            name,
        ] => intelligence::apply(pool, account, prior, name, false).await,
        [
            "--retire-intelligence-plan",
            account,
            "--if-current",
            prior,
            "--confirm-database",
            name,
        ] => intelligence::apply(pool, account, prior, name, true).await,
        ["--expired-grants"] => auth::expired(pool, None).await,
        ["--usage-report"] => media::quota::report(pool).await,
        ["--check-schema"] => schema::check(pool).await,
        ["--migrate-only", "--confirm-database", name] => {
            schema::migrate(pool, Some(name)).await?;
            schema::check(pool).await
        }
        ["--prune-expired-grants", "--confirm-database", name] => {
            auth::expired(pool, Some(name)).await
        }
        ["--provision-workspace", "--confirm-database", name] => auth::provision(pool, name).await,
        [
            "--invalidate-restored-credentials",
            "--confirm-database",
            name,
        ] => restore::invalidate(pool, name).await,
        [
            "--set-default-recording-limit",
            limit,
            "--if-current",
            prior,
            "--confirm-database",
            name,
        ] => media::quota::set_default(pool, name, limit, prior).await,
        ["--set-recording-limit", id, limit] => media::quota::operator(pool, id, limit, None).await,
        ["--set-recording-limit", id, limit, "--if-current", prior] => {
            media::quota::operator(pool, id, limit, Some(prior)).await
        }
        ["--reset-password", name] => auth::recover(pool, name).await,
        ["--init-media-probe"] => {
            media::configure().map_err(|e| e.1)?;
            schema::prepare(pool, false).await?;
            media::probe::initialize(pool).await.map_err(|_|"Shared media check failed. Verify the original S3 bucket, its permissions and the database backup.")?;
            println!("Shared media identity verified.");
            Ok(())
        }
        ["--audit-media" | "--clean-media"] => {
            media::configure().map_err(|e| e.1)?;
            media::probe::configure(pool, false)
                .await
                .map_err(|e| e.1)?;
            media::maintain(pool, args == ["--clean-media"])
                .await
                .map_err(|e| e.1)?;
            Ok(())
        }
        [
            "--prune-expired-grants"
            | "--provision-workspace"
            | "--invalidate-restored-credentials"
            | "--migrate-only",
            ..,
        ] => Err("Expected --confirm-database DATABASE".into()),
        _ => Err("Invalid command. See quill_server --help for the expected arguments.".into()),
    }
}
