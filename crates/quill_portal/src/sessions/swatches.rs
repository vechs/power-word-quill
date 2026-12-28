//! Highlight draft selection. Only Save sends a versioned transcript change.
use super::*;
use quill_design::transcript::{SWATCH_LABELS, SWATCH_ROWS};

pub(super) fn grid(value: &str) -> Node {
    let selected = value
        .parse::<usize>()
        .ok()
        .filter(|i| *i < SWATCH_LABELS.len())
        .unwrap_or(0);
    let rows = SWATCH_ROWS.into_iter().map(|row| {
        group(
            "row swatch-row",
            row.into_iter()
                .map(|number| {
                    let i = usize::from(number);
                    command(SWATCH_LABELS[i], format!("s:swatch:{number}"))
                        .class("swatch")
                        .value(number.to_string())
                        .checked(selected == i)
                })
                .collect(),
        )
    });
    group(
        "swatch-field",
        vec![
            caption("span", "Sticky note colour"),
            group("swatch-grid", rows.collect())
                .hint("Sticky note colour")
                .child(node("hr"))
                .child(
                    command("Reset", "s:swatch:0")
                        .class("swatch-reset")
                        .hint(SWATCH_LABELS[0])
                        .value("0")
                        .glyph("note")
                        .checked(selected == 0),
                ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> App {
        App {
            selected: json!({"id":"harbour","access":{"edit":true}}),
            workspace: json!({"role":"editor"}),
            tab: "Transcript".into(),
            transcript: json!({"version":3, "lines":[
                {"id":"first","speaker":"Taylor","text":"The bell rang","notes":[
                    {"id":"bell","text":"bell","start":4,"end":8,"colour":2},
                    {"id":"sibling","text":"rang","colour":5}
                ]}
            ]}),
            ..Default::default()
        }
    }

    #[test]
    fn selection_only_changes_the_current_highlight_draft_until_save() {
        let mut app = editor();
        app.sessions_action("s:highlight:0:0", "");
        let grid = grid(app.get("colour"));
        let rows = &grid.children[1].children;
        assert_eq!(rows[0].children.len(), 5);
        assert_eq!(rows[1].children.len(), 5);
        assert!(rows[0].children[1].checked);
        app.sessions_action(&rows[1].children[4].action, "");
        assert_eq!(app.get("colour"), "10");
        app.sessions_action("s:swatch:11", "");
        assert_eq!(app.get("colour"), "10");
        app.sessions_action(&rows[3].action, "");
        assert_eq!(app.get("colour"), "0");
        assert!(app.effects.is_empty());
        app.close();
        app.sessions_action("s:highlight:0:0", "");
        assert_eq!(app.get("colour"), "2");
        app.sessions_action("s:swatch:3", "");
        app.sessions_action("s:save", "");
        let body = &app.effects[0]["body"];
        assert_eq!(body["base"], 3);
        let mut expected = app.transcript["lines"][0]["notes"].clone();
        expected[0]["colour"] = json!(3);
        assert_eq!(body["changes"][0]["notes"], expected);
    }

    #[test]
    fn new_highlight_starts_on_theme_and_rejects_stale_or_revoked_choices() {
        let mut app = editor();
        app.sessions_action("s:highlight:0", "");
        assert_eq!(app.get("colour"), "0");
        app.selected["access"]["edit"] = json!(false);
        app.sessions_action("s:swatch:1", "");
        assert_eq!(app.get("colour"), "0");
        app.selected["access"]["edit"] = json!(true);
        app.transcript["version"] = json!(4);
        app.sessions_action("s:swatch:1", "");
        app.sessions_action("s:save", "");
        assert_eq!(app.get("colour"), "0");
        assert!(app.effects.is_empty());
    }
}
