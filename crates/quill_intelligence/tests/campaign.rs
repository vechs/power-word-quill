//! Synthetic, pre-authorised campaign evidence only.
use quill_intelligence::review::{review, Evidence, Insight, Relation};

fn entry<'a>(id: &'a str, title: &'a str, text: &'a str) -> Evidence<'a> {
    Evidence {
        id,
        title,
        text,
        category: "Character",
        status: "statement",
        aliases: &[],
    }
}

#[test]
fn matches_private_aliases_only_if_supplied_and_preserves_both_claims() {
    let mut claims = [
        entry("1", "Captain Blue", "The keeper is alive."),
        entry("2", "Lark", "The keeper is dead."),
        Evidence {
            category: "Location",
            ..entry("3", "Lark", "The keeper is alive.")
        },
    ];
    assert!(review(&claims).suggestions.is_empty());
    claims[0].aliases = &["LARK", "lark"];
    let report = review(&claims);
    assert_eq!(
        report.suggestions,
        [Insight {
            first: 0,
            second: 1,
            relation: Relation::Contradiction
        }]
    );
    assert_eq!(report.recap, [0, 1, 2]);
    assert_eq!(report.unresolved, [1]);
    assert_eq!(claims[1].status, "statement");
    claims[1].text = "A captain on the coast.";
    assert_eq!(review(&claims).suggestions[0].relation, Relation::Alias);
    assert!(!format!("{:?}", claims[0]).contains("keeper"));
}

#[test]
fn interleaved_reports_preserve_status_disagreements_and_changes() {
    let claims = [
        entry("1", "Iris", "She was on board."),
        entry("2", "Iris", "She joined the watch."),
        entry("3", "Iris", "She was not on board."),
        entry("4", "Iris", "She was  NOT on board."),
        Evidence {
            status: "theory",
            ..entry("5", "Iris", "She was not on board.")
        },
        entry("6", "Iris", "The key was not found."),
    ];
    let report = review(&claims);
    assert_eq!(report.recap, [0, 1, 2, 4, 5]);
    for (first, second, relation) in [
        (0, 1, Relation::Progression),
        (0, 2, Relation::Contradiction),
        (2, 3, Relation::Duplicate),
    ] {
        assert!(report.suggestions.contains(&Insight {
            first,
            second,
            relation
        }));
    }
    assert!(!report.suggestions.iter().any(|i| i.second == 5));
}

#[test]
fn only_confirmed_explicit_quest_closure_retires_an_earlier_lead() {
    let quest = |id, title, text| Evidence {
        category: "Quest",
        ..entry(id, title, text)
    };
    let mut claims = [
        quest("1", "Missing boat", "Find the ferry."),
        quest("2", "Crossing", "Locate the key."),
        quest("3", "Missing boat", "Quest completed."),
        entry("4", "Keeper", "Who opened the gate?"),
        entry("5", "Witness", "She promised to return."),
    ];
    assert_eq!(review(&claims).unresolved, [0, 1, 3, 4]);
    claims[2].status = "confirmed";
    assert_eq!(review(&claims).unresolved, [1, 3, 4]);
    claims[2].text = "Quest not completed.";
    assert_eq!(review(&claims).unresolved, [0, 1, 2, 3, 4]);
}

#[test]
fn bounded_recap_omits_ambiguous_ids_and_retains_narrative_evidence() {
    let ids: Vec<_> = (0..40).map(|i| i.to_string()).collect();
    let mut claims = ids
        .iter()
        .map(|id| entry(id, id, "Unverified."))
        .collect::<Vec<_>>();
    claims[0].category = "Session";
    claims[1].category = "Event";
    claims[39].id = claims[38].id;
    claims[37].id = "";
    claims[36].text = "";
    let report = review(&claims);
    assert_eq!(report.recap.len(), 12);
    assert_eq!(&report.recap[..2], &[0, 1]);
    assert_eq!(report.recap.last(), Some(&35));
}
