//! Two simultaneous suggestions can share an author review. Never combine
//! unreviewed metadata, overlapping lines or different material revisions.
use super::*;

const CONFLICT: ApiError = ApiError(
    StatusCode::CONFLICT,
    "These suggestions overlap. Review each one separately.",
);

struct Edit<'a> {
    start: usize,
    end: usize,
    insert: &'a str,
}

// Keep complete lines. A suggestion editing several paragraphs reserves the
// entire interval, even if there are some untouched lines in the middle.
fn edit<'a>(base: &str, changed: &'a str) -> Edit<'a> {
    let start: usize = base
        .split_inclusive('\n')
        .zip(changed.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    let suffix: usize = base[start..]
        .split_inclusive('\n')
        .rev()
        .zip(changed[start..].split_inclusive('\n').rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    Edit {
        start,
        end: base.len() - suffix,
        insert: &changed[start..changed.len() - suffix],
    }
}

fn join(base: &str, a: &str, b: &str) -> ApiResult<String> {
    if a == b {
        return Ok(a.into());
    }
    let mut first = edit(base, a);
    let mut second = edit(base, b);
    if first.start > second.start {
        std::mem::swap(&mut first, &mut second);
    }
    if first.start == second.start || first.end > second.start {
        return Err(CONFLICT);
    }
    let text = [
        &base[..first.start],
        first.insert,
        &base[first.end..second.start],
        second.insert,
        &base[second.end..],
    ]
    .concat();
    if text.len() > 1_048_576 || text.trim().is_empty() || text == base {
        return Err(CONFLICT);
    }
    Ok(text)
}

pub(super) struct Joint {
    pub patch: Value,
    pub first: Uuid,
    pub second: Uuid,
}

// The caller holds a shared or exclusive material lock and has checked the
// current audience, version and authorship. Withdrawals take the same lock.
pub(super) async fn combine(
    tx: &mut auth::Tx,
    thread: &Thread,
    base: i64,
    pair: [Uuid; 2],
) -> ApiResult<Joint> {
    if pair[0] == pair[1] {
        return Err(INVALID);
    }
    type PairRow = (
        Uuid,
        Uuid,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    let row:PairRow=sqlx::query_as(
        "SELECT a.proposer,b.proposer,a.title,b.title,a.body,b.body,m.body->>'text'
         FROM materials m JOIN material_proposals a
         ON (a.workspace_id,a.campaign_id,a.material_id,a.base)=(m.workspace_id,m.campaign_id,m.id,m.version)
         JOIN material_proposals b
         ON (b.workspace_id,b.campaign_id,b.material_id,b.base)=(m.workspace_id,m.campaign_id,m.id,m.version)
         WHERE (m.workspace_id,m.campaign_id,m.id,m.version,a.id,b.id)=($1,$2,$3,$4,$5,$6)")
        .bind(thread.wid).bind(thread.cid).bind(thread.id).bind(base).bind(pair[0]).bind(pair[1]).fetch_one(&mut **tx).await?;
    let (first, second, title_a, title_b, body_a, body_b, original) = row;
    if title_a.is_some() && title_b.is_some() && title_a != title_b {
        return Err(CONFLICT);
    }
    let mut patch = json!({});
    if let Some(title) = title_a.or(title_b) {
        patch["title"] = json!(title)
    }
    if let Some(text) = match (body_a, body_b) {
        (Some(a), Some(b)) => Some(join(&original, &a, &b)?),
        (a, b) => a.or(b),
    } {
        patch["text"] = json!(text)
    }
    Ok(Joint {
        patch,
        first,
        second,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_line_edits_commute_without_reflow() {
        let original = "岸\r\nNext\n🏮";
        for (a, b, expected) in [
            ("港\r\nNext\n🏮", "岸\r\nNext\n🔑", "港\r\nNext\n🔑"),
            ("Next\n🏮", "岸\r\n🙋\nNext\n🏮", "🙋\nNext\n🏮"),
            ("岸\r\n🏮", "岸\r\nNext\n⚓", "岸\r\n⚓"),
        ] {
            assert_eq!(join(original, a, b).ok().as_deref(), Some(expected));
            assert_eq!(join(original, b, a).ok().as_deref(), Some(expected));
        }
    }
    #[test]
    fn overlapping_empty_and_oversize_changes_fail_closed() {
        assert!(join("a\nb", "x\nb", "y\nb").is_err());
        assert!(join("a\nb", "x\na\nb", "y\na\nb").is_err());
        assert!(join("a\nb\n", "a\n", "b\n").is_err());
        let large = "x".repeat(600_000);
        assert!(join("a\nb", &format!("{large}\nb"), &format!("a\n{large}")).is_err());
    }
}
