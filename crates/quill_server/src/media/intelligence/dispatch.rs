//! Claim exactly one prompt. No managed credential can read audio, accept
//! arbitrary Jobs prompts or list the workspace.
use super::*;

fn region(token: &[u8]) -> Option<String> {
    let secret = env::var("PWQ_MANAGED_WORKER_TOKEN").ok()?;
    if !secret.starts_with("worker_")
        || secret.len() < 39
        || Sha256::digest(secret.as_bytes()).as_slice() != token
    {
        return None;
    }
    env::var("PWQ_INFERENCE_REGION")
        .ok()
        .filter(|s| !s.is_empty())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::media) struct Usage {
    input_tokens: u64,
    output_tokens: u64,
    model: Option<String>,
}

pub(in crate::media) async fn claim(
    tx: &mut Tx,
    headers: &HeaderMap,
    hash: &[u8],
) -> ApiResult<Option<Value>> {
    let region = region(hash);
    let budget = headers
        .get("PWQ-Prompt-Bytes")
        .and_then(|v| v.to_str().ok()?.parse::<i32>().ok())
        .unwrap_or(16384);
    if headers.get("PWQ-Intelligence").is_none_or(|v| v != "1") || budget < 1 {
        return Ok(region.map(|_| Value::Null));
    }
    let workspace = if region.is_none() {
        let Some(w)=sqlx::query_scalar::<_,Uuid>("UPDATE inference_workers SET last_seen=now() WHERE token_hash=$1 AND 'llm'=ANY(capabilities) RETURNING workspace_id")
        .bind(hash).fetch_optional(&mut **tx).await? else{return Ok(None)};
        Some(w)
    } else {
        None
    };
    // Avoid a global queue scan for each idle worker poll.
    let model = headers
        .get("PWQ-Model-Alias")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let charge = region.is_some() && crate::entitlements::managed();
    let limit = |key: &str| {
        headers
            .get(key)
            .and_then(|v| v.to_str().ok()?.parse::<i32>().ok())
    };
    let limits = limit("PWQ-Context-Tokens").zip(limit("PWQ-Output-Tokens"));
    if charge && (model.is_empty() || limits.is_none()) {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "Managed jobs require model and token limits",
        ));
    }
    if charge && !super::models(tx).await?.iter().any(|alias| alias == model) {
        // An unpriced worker cannot consume or fail a job for another worker.
        return Ok(Some(Value::Null));
    }
    let lease = Uuid::new_v4();
    let task:Option<(Uuid,String)>=sqlx::query_as(
 "WITH candidate AS (
    SELECT id FROM intelligence_runs r WHERE status='queued' AND deadline>now()
    AND ((location='workspace' AND workspace_id=$1) OR (location<>'workspace' AND region=$2))
    AND (requested_model IS NULL OR requested_model=$6) AND octet_length(batches->0->>'prompt')<=$5 AND pwq_run_current(r)
    AND pwq_run_funded(r)
    ORDER BY (question<>'' OR updated<now()-interval '1 minute') DESC,updated,id
    LIMIT 1 FOR UPDATE SKIP LOCKED)
 UPDATE intelligence_runs r SET lease=$3,worker_hash=$4,status='running',expires=now()+interval '2 minutes'
 FROM candidate WHERE r.id=candidate.id RETURNING r.id,r.batches->0->>'prompt'")
 .bind(workspace).bind(&region).bind(lease).bind(hash).bind(budget).bind(model).fetch_optional(&mut **tx).await?;
    if charge && let (Some((id, _)), Some((context, output))) = (&task, limits) {
        let reserved: bool = sqlx::query_scalar(if crate::entitlements::policy() {
            "SELECT public.pwq_policy_reserve($1,$2,$3,$4,$5)"
        } else {
            "SELECT public.pwq_reserve_model($1,$2,$3,$4,$5)"
        })
        .bind(id)
        .bind(lease)
        .bind(model)
        .bind(context)
        .bind(output)
        .fetch_one(&mut **tx)
        .await?;
        if !reserved {
            // Never release a prompt without a reservation. Allow an explicit
            // retry after funding changes without starving other queued runs.
            sqlx::query("UPDATE intelligence_runs SET status='failed',lease=NULL,worker_hash=NULL,updated=now() WHERE id=$1")
                .bind(id).execute(&mut **tx).await?;
            return Ok(Some(Value::Null));
        }
    }
    Ok(match task {
        Some((id, prompt)) => Some(json!({"id":id,"lease":lease,"kind":"llm","prompt":prompt})),
        None => region.map(|_| Value::Null),
    })
}

// The client cannot choose the job type. Dispatch only if this UUID belongs
// to a managed or workspace review, then check the exact live lease.
pub(in crate::media) async fn update(
    s: &AppState,
    id: Uuid,
    headers: &HeaderMap,
    hash: &[u8],
    completion: Option<(Option<&str>, Option<&Usage>)>,
) -> ApiResult<bool> {
    let mut tx = s.pool.begin().await?;
    let lease: Uuid = header(headers, "job-lease")?.parse().map_err(|_| DENIED)?;
    let Some(row)=sqlx::query("SELECT requester,workspace_id,region,status,worker_hash,lease,wizard_entry IS NOT NULL AS wizard,expires>clock_timestamp() AND deadline>now() AS current,
 pwq_run_current(r) AND pwq_run_funded(r) AS allowed FROM intelligence_runs r WHERE id=$1 FOR UPDATE")
    .bind(id).fetch_optional(&mut *tx).await? else{return Ok(false)};
    if row.try_get::<&str, _>("status")? != "running"
        || row.try_get::<Option<Uuid>, _>("lease")? != Some(lease)
        || row.try_get::<Option<&[u8]>, _>("worker_hash")? != Some(hash)
        || !row.try_get::<bool, _>("current")?
        || !row.try_get::<bool, _>("allowed")?
    {
        return Err(DENIED);
    }
    let user: Uuid = row.try_get("requester")?;
    if let Some(required) = row.try_get::<Option<String>, _>("region")? {
        if region(hash).as_ref() != Some(&required) {
            return Err(DENIED);
        }
    } else {
        sqlx::query("SELECT id FROM inference_workers WHERE token_hash=$1 AND workspace_id=$2 AND 'llm'=ANY(capabilities) FOR SHARE")
     .bind(hash).bind(row.try_get::<Uuid,_>("workspace_id")?).fetch_optional(&mut *tx).await?.ok_or(DENIED)?;
    }
    if let Some((text, usage)) = completion {
        // Missing counters leave the conservative reservation in place.
        // A duplicate report cannot pass the locked lease checks above.
        if row.try_get::<Option<&str>, _>("region")?.is_some()
            && crate::entitlements::managed()
            && let Some(counts) = usage
            && let Some(alias) = &counts.model
        {
            let measured: bool = sqlx::query_scalar(if crate::entitlements::policy() {
                "SELECT public.pwq_policy_settle($1,$2,$3,$4,$5)"
            } else {
                "SELECT public.pwq_settle_model($1,$2,$3,$4,$5)"
            })
            .bind(id)
            .bind(lease)
            .bind(alias)
            .bind(i32::try_from(counts.input_tokens).map_err(|_| INVALID)?)
            .bind(i32::try_from(counts.output_tokens).map_err(|_| INVALID)?)
            .fetch_one(&mut *tx)
            .await?;
            if !measured {
                return Err(INVALID);
            }
        }
        if row.try_get::<bool, _>("wizard")? {
            super::action_rules::complete(&mut tx, id, text, usage).await?;
        } else {
            complete(&mut tx, id, text, usage).await?;
        }
        crate::changes::account(&mut tx, user).await?;
    } else {
        sqlx::query("UPDATE intelligence_runs SET expires=now()+interval '2 minutes' WHERE id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

async fn complete(
    tx: &mut Tx,
    id: Uuid,
    text: Option<&str>,
    usage: Option<&Usage>,
) -> ApiResult<()> {
    let row=sqlx::query("SELECT batches, drafts, synthesis, question, completed, (SELECT count(*)>1 FROM jsonb_object_keys(anchors)) AS previous FROM intelligence_runs WHERE id=$1")
   .bind(id).fetch_one(&mut **tx).await?;
    let sqlx::types::Json(mut batches): sqlx::types::Json<Vec<Batch>> = row.try_get("batches")?;
    let sqlx::types::Json(mut claims): sqlx::types::Json<Vec<Claim>> = row.try_get("drafts")?;
    let mut synthesis: bool = row.try_get("synthesis")?;
    let question: &str = row.try_get("question")?;
    let completed: i32 = row.try_get("completed")?;
    let previous: bool = row.try_get("previous")?;
    let (input, output, model) = counters(usage);
    let Some(mut new) = text
        .and_then(|v| batches.first()?.proposals(v).ok())
        .filter(|items| {
            (!synthesis && question.is_empty()) || items.iter().all(|v| v.category == "Session")
        })
        .filter(|items| {
            items.len() + claims.len() <= 2048 && text.is_some_and(|v| v.len() <= 65536)
        })
    else {
        sqlx::query("UPDATE intelligence_runs SET status='failed',lease=NULL,worker_hash=NULL,updated=now(),input_tokens=input_tokens+$2,output_tokens=output_tokens+$3 WHERE id=$1")
    .bind(id).bind(input).bind(output).execute(&mut **tx).await?;
        return Ok(());
    };
    batches.remove(0);
    if synthesis {
        new.extend(claims);
        claims = new
    } else {
        claims.extend(new)
    }
    claims = quill_intelligence::deduplicate(claims);
    if batches.is_empty() && !synthesis && completed > 0 {
        batches =
            quill_intelligence::synthesis(&claims, question, MAX_BATCH).map_err(|_| too_large())?;
        synthesis = true;
    }
    let done = batches.is_empty();
    let mut drafts = json!(claims);
    if done {
        for item in drafts.as_array_mut().ok_or(INVALID)? {
            item["decision"] = json!(if previous { "reconcile" } else { "pending" });
        }
        sqlx::query("UPDATE intelligence_usage SET settled=true WHERE run=$1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    sqlx::query("UPDATE intelligence_runs SET batches=$2,drafts=$3,synthesis=$4,completed=completed+1,total=completed+1+$5,
 status=$6,lease=NULL,worker_hash=NULL,updated=now(),input_tokens=input_tokens+$7,output_tokens=output_tokens+$8,model=COALESCE($9,model) WHERE id=$1")
 .bind(id).bind(sqlx::types::Json(&batches)).bind(drafts).bind(synthesis).bind(batches.len() as i32)
 .bind(if done{"completed"}else{"queued"}).bind(input).bind(output).bind(model).execute(&mut **tx).await?;
    Ok(())
}

pub(super) fn counters(usage: Option<&Usage>) -> (i64, i64, Option<&str>) {
    usage.map_or((0, 0, None), |v| {
        (
            v.input_tokens.min(1_000_000_000) as i64,
            v.output_tokens.min(1_000_000_000) as i64,
            v.model
                .as_deref()
                .filter(|m| m.len() <= 160 && !m.chars().any(char::is_control)),
        )
    })
}
