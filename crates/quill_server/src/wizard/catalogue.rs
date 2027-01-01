//! Issue read grants only. PWQ Server never fetches a Foundry document.
//! The bounded query is signed verbatim and delivered by the foreground host.
use super::*;

// The campaign record overrides the workspace default after an ownership transfer.
// All callers hold the campaign lock and have rechecked current membership.
pub(super) async fn owns(tx: &mut auth::Tx, wid: Uuid, cid: Uuid, actor: Uuid) -> ApiResult<bool> {
    Ok(sqlx::query_scalar("SELECT coalesce(
        (SELECT user_id FROM campaign_owners WHERE workspace_id=$1 AND campaign_id=$2),
        (SELECT user_id FROM memberships WHERE workspace_id=$1 AND role='owner')) IS NOT DISTINCT FROM $3")
        .bind(wid).bind(cid).bind(actor).fetch_one(&mut **tx).await?)
}

pub(super) fn provider(wid: Uuid, cid: Uuid, owned: bool, target: &Value) -> Value {
    let preferred = if relay::managed_configured() {
        "foundry"
    } else {
        "operator"
    };
    let mut info = json!({"preferred":preferred,"available":owned});
    if owned && !target.is_null() {
        info["source"] = json!(prefix(wid, cid, target));
    }
    info
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct QueryBody {
    base: i64,
    destination: Value,
    request: CatalogueQuery,
}
#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum CatalogueQuery {
    Open {},
    Close {
        lease: Uuid,
    },
    Search {
        lease: Uuid,
        kind: String,
        component: String,
        q: String,
        remaster: bool,
        page: u16,
    },
    Read {
        lease: Uuid,
        handle: u16,
        version: u32,
    },
    Verify {
        lease: Uuid,
        handle: u16,
        version: u32,
    },
    Check {},
}

pub(super) async fn grant(
    State(state): State<AppState>,
    user: WizardUser,
    Path((wid, cid)): Path<(Uuid, Uuid)>,
    Json(body): Json<QueryBody>,
) -> ApiResult<Json<Value>> {
    let (mut tx, gm) = design(&state.pool, &user, wid, cid).await?;
    if !owns(&mut tx, wid, cid, gm).await? {
        return Err(DENIED);
    }
    let (system, revision) = current(&mut tx, wid, cid).await?;
    if system != "pf2e" || revision != body.base {
        return Err(STALE);
    }
    match &body.request {
        CatalogueQuery::Search {
            q,
            kind,
            page,
            component,
            ..
        } if q.len() > 150
            || q.chars().count() > 80
            || q.chars().any(char::is_control)
            || *page >= 2000
            || !matches!(kind.as_str(), "monster" | "item" | "reference")
            || !matches!(
                component.as_str(),
                "" | "actions"
                    | "passives"
                    | "items"
                    | "effects"
                    | "attacks"
                    | "traits"
                    | "languages"
                    | "skills"
            ) =>
        {
            return Err(INVALID);
        }
        CatalogueQuery::Read { handle, .. } | CatalogueQuery::Verify { handle, .. }
            if *handle >= 40000 =>
        {
            return Err(INVALID);
        }
        CatalogueQuery::Check {} => {
            let (_, target) = relay::review_provider(&mut tx, wid, cid, gm).await?;
            if target.is_null() || target != body.destination {
                return Err(DENIED);
            }
            tx.commit().await?;
            return Ok(Json(json!({"current":true})));
        }
        _ => {}
    }
    let grant = relay::catalogue_grant(
        &mut tx,
        wid,
        cid,
        gm,
        &body.destination,
        json!(body.request),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(grant))
}

fn prefix(wid: Uuid, cid: Uuid, target: &Value) -> String {
    format!(
        "foundry:{}:",
        relay::fingerprint(&json!([wid, cid, target]))
    )
}

pub(super) fn restricted(rows: &Value) -> bool {
    rows.as_array()
        .is_some_and(|rows| rows.iter().any(|v| v["license"] == "Foundry"))
}

pub(super) fn destination(wid: Uuid, cid: Uuid, target: &Value, rows: &Value) -> ApiResult<()> {
    let prefix = prefix(wid, cid, target);
    if rows.as_array().is_none_or(|rows| {
        rows.is_empty()
            || rows.iter().any(|row| {
                row["license"] != "Foundry"
                    || !row["id"].as_str().is_some_and(|s| s.starts_with(&prefix))
            })
    }) {
        return Err(DENIED);
    }
    Ok(())
}

pub(super) async fn attach(
    tx: &mut auth::Tx,
    (wid, cid, gm): (Uuid, Uuid, Uuid),
    system: &str,
    mut prior: Value,
    keys: &[String],
) -> ApiResult<Value> {
    if keys.len() > 32 {
        return Err(INVALID);
    }
    for key in keys.iter().filter(|key| key.starts_with("foundry:")) {
        let rows = prior.as_array_mut().ok_or(INVALID)?;
        if rows.iter().any(|v| v["id"] == *key) {
            continue;
        }
        let (_, target) = relay::review_provider(tx, wid, cid, gm).await?;
        if target.is_null() || system != "pf2e" || !owns(tx, wid, cid, gm).await? {
            return Err(DENIED);
        }
        let title = key.strip_prefix(&prefix(wid, cid, &target)).ok_or(DENIED)?;
        if title.trim().is_empty()
            || title.len() > 640
            || title.chars().any(char::is_control)
            || title.contains(['<', '>'])
        {
            return Err(INVALID);
        }
        rights::add(
            rows,
            &json!({"id":key,"license":"Foundry","system":"pf2e","publication":title,
            "revision":target["revision"].to_string(),"ai":false,"export":false,
            "notice":"Campaign only. Return to the original paired world only. No AI or external transfer."}),
        )?;
    }
    Ok(prior)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_sources_cannot_follow_a_repair_or_cross_campaigns() {
        let (wid, cid) = (Uuid::new_v4(), Uuid::new_v4());
        let target = json!({"world":"sea","revision":3});
        let rows = json!([{"license":"Foundry","id":format!("{}Book",prefix(wid,cid,&target)),"ai":false,"export":false}]);
        assert!(restricted(&rows));
        assert!(rights::export(&rows).is_err());
        assert!(destination(wid, cid, &target, &rows).is_ok());
        assert!(destination(wid, Uuid::new_v4(), &target, &rows).is_err());
        assert!(destination(wid, cid, &json!({"world":"sea","revision":4}), &rows).is_err());
    }
}
