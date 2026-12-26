//! Create a fresh workspace and owner atomically. Never attach an existing
//! account or turn a repeated provisioning request into a password reset.
use super::*;
use std::io::{IsTerminal, Read};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CONFLICT: &str = "Workspace or owner already exists with different provisioning details.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    workspace_id: Uuid,
    name: String,
    owner: String,
    password: String,
    #[serde(deserialize_with = "Option::deserialize")]
    recording_limit: Option<i64>,
}

fn request() -> Result<Request> {
    let input = std::io::stdin();
    if input.is_terminal() {
        return Err(
            "Redirect a private workspace provisioning JSON file to standard input.".into(),
        );
    }
    let mut data = Vec::new();
    input.take(8193).read_to_end(&mut data)?;
    if data.len() > 8192 {
        return Err("Workspace request too large.".into());
    }
    // Never echo the original JSON or a parser error containing a secret.
    let mut body: Request =
        serde_json::from_slice(&data).map_err(|_| "Invalid workspace request.")?;
    body.owner = username(&body.owner).map_err(|_| "Invalid owner username.")?;
    body.name = body.name.trim().to_owned();
    if body.workspace_id.is_nil()
        || body.name.is_empty()
        || body.name.len() > 160
        || body.name.chars().any(char::is_control)
        || body.password.contains(['\n', '\r', '\0'])
        || !(12..=512).contains(&body.password.len())
        || body
            .recording_limit
            .is_some_and(|n| !(0..=media::quota::MAX_LIMIT).contains(&n))
    {
        return Err("Invalid workspace settings.".into());
    }
    Ok(body)
}

async fn provision_in(tx: &mut Tx, body: &Request) -> Result<bool> {
    let wid = body.workspace_id;
    let uid = Uuid::new_v4();
    let new = sqlx::query("INSERT INTO workspaces (id,name) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(wid)
        .bind(&body.name)
        .execute(&mut **tx)
        .await?
        .rows_affected()
        == 1;
    if !new {
        // A successful retry must identify the same provisioned workspace,
        // initial owner and current settings. Reject changed credentials.
        let encoded: String = sqlx::query_scalar(
            "SELECT u.password_hash FROM workspaces w
             JOIN memberships m ON w.id=m.workspace_id AND m.role='owner'
             JOIN users u ON u.id=m.user_id
             JOIN recording_limits r ON r.workspace_id=w.id
             WHERE w.id=$1 AND w.name=$2 AND u.username=$3
               AND r.operator_limit IS NOT DISTINCT FROM $4
               AND EXISTS (SELECT FROM workspace_audit a WHERE a.workspace_id=w.id
                   AND a.action='Provisioned workspace' AND a.subject=u.id AND a.actor IS NULL)
             FOR SHARE OF w,m,u,r",
        )
        .bind(wid)
        .bind(&body.name)
        .bind(&body.owner)
        .bind(body.recording_limit)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(CONFLICT)?;
        let parsed = PasswordHash::new(&encoded).map_err(|_| CONFLICT)?;
        Argon2::default()
            .verify_password(body.password.as_bytes(), &parsed)
            .map_err(|_| CONFLICT)?;
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO users(id,username,password_hash) VALUES ($1,$2,$3)
                ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(uid)
    .bind(&body.owner)
    .bind(hash(&body.password).map_err(|e| e.1)?)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(CONFLICT)?;
    sqlx::query("INSERT INTO memberships VALUES ($1,$2,'owner',NULL)")
        .bind(wid)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO recording_limits(workspace_id,operator_limit) VALUES($1,$2)")
        .bind(wid)
        .bind(body.recording_limit)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO workspace_audit(workspace_id,action,subject,next_role) VALUES($1,'Provisioned workspace',$2,'owner')")
        .bind(wid).bind(uid).execute(&mut **tx).await?;
    crate::changes::workspace(tx, wid).await?;
    crate::changes::account(tx, uid).await?;
    Ok(true)
}

pub(crate) async fn provision(pool: &PgPool, database: &str) -> Result<()> {
    let body = request()?;
    let mut tx = pool.begin().await?;
    schema::confirm(&mut tx, database).await?;
    // Serialize with migration and first-launch account creation. Normal
    // requests do not take this advisory lock.
    sqlx::query("SELECT pg_advisory_xact_lock(80818283)")
        .execute(&mut *tx)
        .await?;
    schema::current(&mut tx).await?;
    let created = provision_in(&mut tx, &body).await.map_err(
        |_| "Workspace provisioning failed. Verify owner, workspace ID, settings and database.",
    )?;
    tx.commit().await?;
    println!(
        "{}",
        json!({"workspace_id":body.workspace_id,"created":created})
    );
    Ok(())
}
