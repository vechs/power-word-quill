//! Pathfinder 2e GM Core pp. 75–76 encounter estimates for editors and the server.
//! XP is a threat budget. It is not the award for each party member.

/// A single proposed change to one group. Never remove a named group or change
/// its level, since a level can be tied to an exact creature at GM review.
#[derive(Debug, PartialEq, Eq)]
pub struct Adjustment {
    /// Zero-based index in the supplied roster.
    pub group: usize,
    /// Proposed new number of creatures in the group.
    pub count: i32,
    /// Total encounter cost for this roster.
    pub xp: i32,
    /// Threat tier after party-size adjustment.
    pub difficulty: &'static str,
}

/// The estimated threat of the current roster and possible one-group edits.
#[derive(Debug)]
pub struct Estimate {
    /// Total encounter cost for this roster.
    pub xp: i32,
    /// Threat tier after party-size adjustment.
    pub difficulty: &'static str,
    /// Threat ceilings in ascending tier order.
    pub budgets: [(&'static str, i32); 5],
    /// Cost of one member of each supplied group, in order.
    pub per_creature: Vec<i32>,
    /// Possible threat changes from changing one count.
    pub alternatives: Vec<Adjustment>,
}

/// Evaluate (level, count) pairs. Reject invalid input before any arithmetic.
/// Suggestions prefer the closest budget within a tier, then the fewest edits.
#[must_use]
pub fn estimate(level: i32, size: i32, groups: &[(i32, i32)]) -> Option<Estimate> {
    if !(1..=20).contains(&level) || !(1..=12).contains(&size) || !(1..=12).contains(&groups.len())
    {
        return None;
    }
    let mut xp = 0;
    let mut per_creature = Vec::with_capacity(groups.len());
    for &(foe, count) in groups {
        if !(-1..=25).contains(&foe) || !(1..=20).contains(&count) {
            return None;
        }
        let index = usize::try_from(foe - level + 4).ok()?;
        let cost = *[10, 15, 20, 30, 40, 60, 80, 120, 160].get(index)?;
        xp += cost * count;
        per_creature.push(cost);
    }
    let budgets = [
        ("Trivial", 10 * size),
        ("Low", 60 + 20 * (size - 4)),
        ("Moderate", 20 * size),
        ("Severe", 30 * size),
        ("Extreme", 40 * size),
    ];
    let difficulty = budgets
        .iter()
        .find(|(_, ceiling)| xp <= *ceiling)
        .map_or("Beyond extreme", |(name, _)| *name);
    let mut alternatives = Vec::new();
    let mut previous = 0;
    for (target, ceiling) in budgets {
        if target != difficulty && ceiling > previous {
            let best = groups
                .iter()
                .enumerate()
                .filter_map(|(group, &(_, old))| {
                    let cost = per_creature[group];
                    let rest = xp - old * cost;
                    let count = ((ceiling - rest) / cost).min(20);
                    let total = rest + count * cost;
                    (count >= 1 && total > previous).then_some((
                        (ceiling - total, (count - old).abs(), group),
                        Adjustment {
                            group,
                            count,
                            xp: total,
                            difficulty: target,
                        },
                    ))
                })
                .min_by_key(|(key, _)| *key);
            if let Some((_, change)) = best {
                alternatives.push(change);
            }
        }
        previous = previous.max(ceiling);
    }
    Some(Estimate {
        xp,
        difficulty,
        budgets,
        per_creature,
        alternatives,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_reproduce_their_estimate_without_dropping_a_group() {
        for size in 1..=12 {
            for foe in 1..=9 {
                let mut roster = [(foe, 3), (3, 1)];
                let current = estimate(5, size, &roster).expect("roster");
                for change in current.alternatives {
                    let old = roster[change.group].1;
                    roster[change.group].1 = change.count;
                    let next = estimate(5, size, &roster).expect("adjustment");
                    assert_eq!((next.xp, next.difficulty), (change.xp, change.difficulty));
                    assert_ne!(current.difficulty, next.difficulty);
                    roster[change.group].1 = old;
                }
            }
        }
    }

    #[test]
    fn extreme_and_invalid_values_stay_bounded() {
        let current = estimate(5, 4, &[(5, 6)]).expect("large group");
        assert_eq!(current.difficulty, "Beyond extreme");
        assert_eq!(
            current
                .alternatives
                .iter()
                .find(|v| v.difficulty == "Moderate")
                .expect("pair")
                .count,
            2
        );
        for group in [(i32::MIN, 1), (1, i32::MAX), (10, 1), (3, 0)] {
            assert!(estimate(5, 4, &[group]).is_none());
        }
    }
}
