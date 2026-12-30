//! Plan from explicit candidate counts only. No access to campaign documents,
//! live Foundry identities or write operations.
use super::*;

/// Choose the closest affordable budget in the requested tier using at most
/// the proposed counts, preferring a smaller roster and then earlier groups.
pub(super) fn propose(mut draft: Value, target: &str) -> ApiResult<Value> {
    let estimate = wizard::validate_draft(&draft)?;
    let tiers = ["trivial", "low", "moderate", "severe", "extreme"];
    let index = tiers.iter().position(|&t| t == target).ok_or(INVALID)?;
    let costs = &estimate["per_creature"];
    let budget = |tier: &str| estimate["budgets"][tier].as_u64().unwrap_or_default() as usize;
    let limit = budget(target);
    let lower = tiers[..index].iter().map(|t| budget(t)).max().unwrap_or(0);
    // Validated PF2e rosters have at most 12 groups of 20 and 480 XP.
    let candidates = draft["creatures"].as_array().ok_or(INVALID)?;
    let mut best = vec![None; limit + 1];
    best[0] = Some((0_u16, [0_u8; 12]));
    for (i, c) in candidates.iter().enumerate() {
        let cost = costs[i].as_u64().ok_or(INVALID)? as usize;
        let available = c["count"].as_u64().ok_or(INVALID)? as usize;
        // Descending order prevents reusing the same group.
        for spent in (0..limit).rev() {
            let Some((count, groups)) = best[spent] else {
                continue;
            };
            for n in 1..=available.min((limit - spent) / cost) {
                let slot = &mut best[spent + n * cost];
                let count = count + n as u16;
                if slot.is_none_or(|(old, _)| count < old) {
                    let mut next = groups;
                    next[i] = n as u8;
                    *slot = Some((count, next));
                }
            }
        }
    }
    let Some((_, counts)) = best.into_iter().skip(lower + 1).rev().flatten().next() else {
        return Ok(json!({"matched":false,"target":target,"budget":limit}));
    };
    let roster = candidates
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count != 0)
        .map(|(c, count)| json!({"name":c["name"],"level":c["level"],"count":count}))
        .collect::<Vec<_>>();
    draft["creatures"] = json!(roster);
    let balance = wizard::validate_draft(&draft)?;
    Ok(json!({"matched":true,"creatures":roster,"balance":balance}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_counts_and_level_checks_apply_before_planning() {
        let mut draft = json!({"system":"pf2e","kind":"encounter","name":"Guard","description":"",
          "party_size":4,"party_level":5,"creatures":[
          {"name":"Guard","level":5,"count":1},{"name":"Scout","level":3,"count":2}]});
        let result = propose(draft.clone(), "moderate").expect("80 XP");
        assert_eq!(result["creatures"], draft["creatures"]);
        assert_eq!(result["balance"]["difficulty"], "Moderate");
        draft["creatures"][1]["count"] = json!(1);
        assert_eq!(
            propose(draft.clone(), "moderate").expect("no fit")["matched"],
            false
        );
        assert!(propose(draft.clone(), "unknown").is_err());
        draft["creatures"][1]["level"] = json!(10);
        assert!(propose(draft, "low").is_err());
    }
}
