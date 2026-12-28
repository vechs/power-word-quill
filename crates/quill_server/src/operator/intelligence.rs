//! One existing account, independent of its workspace memberships. Never
//! reset the usage ledger when an allowance changes or is retired.
use crate::{auth::Tx, changes, schema};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::io::{IsTerminal, Read};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const INVALID: &str = "Expected positive monthly_bytes, a region and a future UTC valid_until (YYYY-MM-DDTHH:MM:SSZ).";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    monthly_bytes: i64,
    region: String,
    valid_until: String,
}

fn request() -> Result<Plan> {
    let input = std::io::stdin();
    if input.is_terminal() {
        return Err("Redirect a private plan JSON file to standard input.".into());
    }
    let mut data = Vec::new();
    input.take(8193).read_to_end(&mut data)?;
    if data.len() > 8192 {
        return Err("Plan request too large.".into());
    }
    let plan: Plan = serde_json::from_slice(&data).map_err(|_| INVALID)?;
    if plan.monthly_bytes <= 0
        || !(1..=48).contains(&plan.region.len())
        || !plan
            .region
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        || plan.valid_until.len() != 20
        || !plan.valid_until.ends_with('Z')
    {
        return Err(INVALID.into());
    }
    Ok(plan)
}

fn account(raw: &str) -> Result<Uuid> {
    Uuid::parse_str(raw)
        .ok()
        .filter(|v| !v.is_nil())
        .ok_or_else(|| "Expected account UUID.".into())
}

async fn report(tx: &mut Tx, id: Uuid, changed: bool) -> Result<Value> {
    // xmin changes on each write. Keep this short-lived token opaque to
    // callers, including accounts that share identical plan settings.
    sqlx::query_scalar(
        r#"SELECT jsonb_build_object('changed',$2::boolean,'account',u.id,
             'revision',coalesce(p.account::text||'/'||p.xmin::text,'absent'),
             'monthly_bytes',p.monthly_bytes,'region',p.region,
             'valid_until',to_char(p.valid_until AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS"Z"'),
             'active',coalesce(p.valid_until>now(),false),
             'settled_bytes',ledger.settled,'reserved_bytes',ledger.reserved)
           FROM users u LEFT JOIN intelligence_plans p ON p.account=u.id
           CROSS JOIN (SELECT coalesce(sum(bytes) FILTER (WHERE settled),0) AS settled,
                        coalesce(sum(bytes) FILTER (WHERE NOT settled),0) AS reserved
                  FROM intelligence_usage WHERE account=$1
                  AND period=date_trunc('month',now() AT TIME ZONE 'UTC')::date) ledger
           WHERE u.id=$1"#,
    )
    .bind(id)
    .bind(changed)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| "Unknown account.".into())
}

pub(super) async fn check(pool: &PgPool, raw: &str) -> Result<()> {
    let id = account(raw)?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    schema::current(&mut tx).await?;
    let data = report(&mut tx, id, false).await?;
    tx.commit().await?;
    println!("{data}");
    Ok(())
}

pub(super) async fn apply(
    pool: &PgPool,
    raw: &str,
    prior: &str,
    database: &str,
    retire: bool,
) -> Result<()> {
    let id = account(raw)?;
    let desired = (!retire).then(request).transpose()?;
    let mut tx = pool.begin().await?;
    schema::confirm(&mut tx, database).await?;
    schema::current(&mut tx).await?;
    // Serialize competing operator commands even on the first grant. A
    // separate statement acquires the same row lock as credit reservations.
    sqlx::query("SELECT id FROM users WHERE id=$1 FOR NO KEY UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or("Unknown account.")?;
    sqlx::query("SELECT account FROM intelligence_plans WHERE account=$1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let before = report(&mut tx, id, false).await?;
    let changed = if let Some(plan) = &desired {
        let valid: bool = sqlx::query_scalar(
            r#"SELECT $1::text::timestamptz>clock_timestamp()
             AND to_char($1::text::timestamptz AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS"Z"')=$1"#,
        )
        .bind(&plan.valid_until)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| INVALID)?;
        if !valid {
            return Err(INVALID.into());
        }
        before["monthly_bytes"] != plan.monthly_bytes
            || before["region"] != plan.region
            || before["valid_until"] != plan.valid_until
    } else {
        before["revision"] != "absent"
    };
    if changed {
        if before["revision"] != prior {
            return Err("Allowance changed. Check the account plan again.".into());
        }
        if let Some(plan) = desired {
            sqlx::query("INSERT INTO intelligence_plans(account,monthly_bytes,region,valid_until)
              VALUES($1,$2,$3,$4::text::timestamptz) ON CONFLICT(account) DO UPDATE SET
              monthly_bytes=excluded.monthly_bytes,region=excluded.region,valid_until=excluded.valid_until")
                .bind(id).bind(plan.monthly_bytes).bind(plan.region).bind(plan.valid_until)
                .execute(&mut *tx).await?;
        } else {
            sqlx::query("DELETE FROM intelligence_plans WHERE account=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        changes::account(&mut tx, id).await?;
    }
    let data = report(&mut tx, id, changed).await?;
    tx.commit().await?;
    println!("{data}");
    Ok(())
}
