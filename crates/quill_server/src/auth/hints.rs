//! A signed group claim can suggest a role. Only an owner can apply it.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

type Policy = BTreeMap<Uuid, BTreeMap<String, String>>;

fn parse(raw: &str) -> Result<Policy, &'static str> {
    if raw.is_empty() {
        return Ok(Policy::new());
    }
    let policy: Policy = serde_json::from_str(raw).map_err(|_| "Invalid PWQ_OIDC_ROLE_HINTS")?;
    for rules in policy.values() {
        for (group, role) in rules {
            if group.is_empty() || !matches!(role.as_str(), "viewer" | "player" | "editor") {
                return Err("Invalid group or role in PWQ_OIDC_ROLE_HINTS");
            }
        }
    }
    Ok(policy)
}

pub(crate) fn validate() -> Result<(), &'static str> {
    parse(&env::var("PWQ_OIDC_ROLE_HINTS").unwrap_or_default()).map(|_| ())
}

fn policy() -> Option<(Policy, Vec<u8>)> {
    let raw = env::var("PWQ_OIDC_ROLE_HINTS").ok()?;
    let rules = parse(&raw).ok()?;
    if rules.is_empty() {
        return None;
    }
    let binding = signin::provider_binding()?;
    Some((rules, digest(&format!("{binding}:{raw}"))))
}

fn suggested<'a>(rules: &'a BTreeMap<String, String>, groups: &Value) -> Option<&'a str> {
    let groups = groups.as_array()?;
    if groups.len() > 1024 || !groups.iter().all(Value::is_string) {
        return None;
    }
    let matches: BTreeSet<_> = groups
        .iter()
        .filter_map(|group| rules.get(group.as_str()?))
        .collect();
    if matches.len() != 1 {
        return None;
    }
    matches.first().map(|r| r.as_str())
}

pub(super) async fn refresh(tx: &mut Tx, uid: Uuid, groups: &Value, expiry: i64) -> ApiResult<()> {
    sqlx::query("DELETE FROM oidc_role_hints WHERE user_id=$1 OR expires<=now()")
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    let Some((policy, binding)) = policy() else {
        return Ok(());
    };
    for (wid, rules) in policy {
        let Some(role) = suggested(&rules, groups) else {
            continue;
        };
        sqlx::query("INSERT INTO oidc_role_hints(workspace_id,user_id,id,policy,proposed,expires)
            SELECT workspace_id,user_id,$3,$4,$5,least(now()+interval '10 minutes',to_timestamp($6::bigint))
            FROM memberships WHERE workspace_id=$1 AND user_id=$2 AND guest_until IS NULL AND role NOT IN ('owner',$5)
            ON CONFLICT (workspace_id,user_id) DO UPDATE SET id=EXCLUDED.id,policy=EXCLUDED.policy,
              proposed=EXCLUDED.proposed,expires=EXCLUDED.expires")
            .bind(wid).bind(uid).bind(Uuid::new_v4()).bind(&binding).bind(role).bind(expiry)
            .execute(&mut **tx).await?;
    }
    Ok(())
}

pub(super) async fn list(
    State(state): State<AppState>,
    user: User,
    Path(wid): Path<Uuid>,
) -> ApiResult<Json<Vec<Value>>> {
    let mut tx = user.owner(&state.pool, wid).await?;
    let Some((_, binding)) = policy() else {
        return Ok(Json(vec![]));
    };
    let data = sqlx::query_scalar(
        "SELECT jsonb_build_object('id',h.id,'user_id',h.user_id,'role',h.proposed)
        FROM oidc_role_hints h JOIN memberships m USING(workspace_id,user_id)
        WHERE h.workspace_id=$1 AND h.policy=$2 AND h.expires>clock_timestamp()
        AND m.guest_until IS NULL AND m.role NOT IN ('owner',h.proposed)",
    )
    .bind(wid)
    .bind(binding)
    .fetch_all(&mut *tx)
    .await?;
    Ok(Json(data))
}

pub(super) async fn consume(
    tx: &mut Tx,
    wid: Uuid,
    target: Uuid,
    proposal: Option<Uuid>,
    role: &str,
) -> ApiResult<()> {
    let stale = ApiError(
        StatusCode::CONFLICT,
        "Role suggestion expired or changed. Refresh settings.",
    );
    if let Some(id) = proposal {
        let Some((_, binding)) = policy() else {
            return Err(stale);
        };
        sqlx::query(
            "DELETE FROM oidc_role_hints WHERE workspace_id=$1 AND user_id=$2 AND id=$3
                      AND proposed=$4 AND expires>clock_timestamp() AND policy=$5 RETURNING id",
        )
        .bind(wid)
        .bind(target)
        .bind(id)
        .bind(role)
        .bind(binding)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(stale)?;
    } else {
        sqlx::query("DELETE FROM oidc_role_hints WHERE workspace_id=$1 AND user_id=$2")
            .bind(wid)
            .bind(target)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicting_missing_and_malformed_groups_never_grant_a_role() {
        let rules = BTreeMap::from([
            ("key".into(), "editor".into()),
            ("gate".into(), "viewer".into()),
        ]);
        assert_eq!(
            suggested(&rules, &json!(["key", "key", "other"])),
            Some("editor")
        );
        for claims in [
            json!(["key", "gate"]),
            Value::Null,
            json!("key"),
            json!(["KEY"]),
            json!(["key", 3]),
        ] {
            assert!(suggested(&rules, &claims).is_none());
        }
        assert!(parse(r#"{"00000000-0000-0000-0000-000000000000":{"key":"owner"}}"#).is_err());
    }
}
