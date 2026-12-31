//! Authorised projections of the shared desktop columns.
use super::*;
use quill_design::{
    board::{self, Group},
    journal::{CATEGORIES, COLLECTIONS, ClaimStatus, collection_name},
    tools::Tool,
};

#[derive(Default)]
pub(super) struct Board {
    group: Group,
    pub(super) focus: Option<usize>,
    pub(super) pages: [usize; 10],
    compact: Option<bool>,
    hide_empty: bool,
}

pub(super) fn status(item: &Value) -> ClaimStatus {
    ClaimStatus::ALL
        .into_iter()
        .find(|state| ClaimStatus::WIRE[*state as usize] == s(item, "status"))
        .unwrap_or_default()
}

fn lane(group: Group, item: &Value) -> Option<usize> {
    let kind = collection(item);
    let state = status(item);
    let quest = category(item) == "Quest";
    match group {
        Group::Status => Some(state.lane()),
        Group::Collection => Some(kind),
        Group::Editorial => (kind < CATEGORIES.len()).then(|| {
            board::editorial_lane(
                state == ClaimStatus::Contradiction,
                state == ClaimStatus::Confirmed,
                item["line"].is_string()
                    || !arr(item, "citations").is_empty()
                    || !arr(item, "sources").is_empty(),
            )
        }),
        Group::Quests | Group::Investigations => {
            let progress = s(item, "progress");
            (kind < CATEGORIES.len()
                && quest == (group == Group::Quests)
                && (quest || !progress.is_empty()))
            .then(|| {
                board::task_lane(
                    progress == "done",
                    progress == "blocked",
                    progress == "active",
                )
            })
        }
    }
}

fn heading(group: Group, i: usize) -> &'static str {
    match group {
        Group::Status => ClaimStatus::LANES[i],
        Group::Collection => collection_name(i),
        Group::Editorial => board::EDITORIAL[i],
        _ => board::TASKS[i],
    }
}
fn can_add(app: &App, group: Group, i: usize) -> bool {
    group.can_create(i)
        && group != Group::Investigations
        && app.role() != "viewer"
        && (group != Group::Status || i != 0 || app.editor())
}
fn group_id(group: Group) -> &'static str {
    match group {
        Group::Status => "Status",
        Group::Collection => "Category",
        _ => group.label_key(),
    }
}

impl App {
    pub(super) fn board_action(&mut self, action: &str, value: &str) {
        let board = &mut self.knowledge.board;
        let group = board.group;
        let index = |suffix: &str| suffix.parse::<usize>().ok().filter(|&i| i < group.lanes());
        match action {
            "k:group" => {
                if let Some(choice) = Group::ALL.into_iter().find(|&g| group_id(g) == value)
                    && choice != group
                {
                    board.group = choice;
                    board.focus = None;
                    board.pages.fill(0);
                }
            }
            "k:lane" => {
                board.focus = (0..group.lanes()).find(|&i| {
                    heading(group, i) == value
                        || group == Group::Collection && COLLECTIONS[i] == value
                })
            }
            "k:compact" | "k:detailed" => board.compact = Some(action == "k:compact"),
            "k:empty" => board.hide_empty = !board.hide_empty,
            _ => {
                let Some((intent, i)) = action.rsplit_once(':') else {
                    return;
                };
                let Some(i) = index(i) else { return };
                match intent {
                    "k:focus-column" => board.focus = (board.focus != Some(i)).then_some(i),
                    "k:forward" => board.pages[i] = board.pages[i].saturating_add(1),
                    "k:backward" => board.pages[i] = board.pages[i].saturating_sub(1),
                    "k:add" if can_add(self, group, i) => {
                        self.new_note("", "");
                        if self.modal != "n:edit"
                            || group == Group::Collection && i == CATEGORIES.len()
                        {
                            return;
                        }
                        self.set("n:kind", "knowledge");
                        match group {
                            Group::Collection => self.set("n:category", CATEGORIES[i]),
                            Group::Status => self.set(
                                "n:status",
                                ClaimStatus::WIRE[ClaimStatus::DEFAULTS[i] as usize],
                            ),
                            Group::Quests => {
                                self.set("n:category", "Quest");
                                self.set("n:progress", ["open", "active", "blocked", "done"][i]);
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn board_view(&self, items: &[&Value], visible: &HashSet<&str>) -> Node {
        let board = &self.knowledge.board;
        let kind = board.group;
        let mut columns = vec![Vec::new(); kind.lanes()];
        for &item in items {
            if let Some(i) = lane(kind, item) {
                columns[i].push(item);
            }
        }
        let mut controls = vec![text("h2", s(&self.selected, "campaign"))];
        if board.compact != Some(true) {
            controls.push(
                named_tool(Tool::CardDensity { compact: false }, "k:compact").class(
                    if board.compact.is_none() {
                        "tool-icon desktop-default"
                    } else {
                        "tool-icon"
                    },
                ),
            );
        }
        if board.compact != Some(false) {
            controls.push(
                named_tool(Tool::CardDensity { compact: true }, "k:detailed").class(
                    if board.compact.is_none() {
                        "tool-icon phone-default"
                    } else {
                        "tool-icon"
                    },
                ),
            );
        }
        if board.focus.is_none() {
            controls.push(
                named_tool(
                    Tool::EmptyColumns {
                        hidden: board.hide_empty,
                    },
                    "k:empty",
                )
                .checked(board.hide_empty),
            );
        }
        // Server material currently exposes progress on quests only. Offer investigations
        // only when the authorised collection contains such a task.
        let options = Group::ALL
            .into_iter()
            .filter(|&g| {
                g != Group::Investigations
                    || kind == g
                    || self.items.iter().any(|v| lane(g, v).is_some())
            })
            .map(|g| (group_id(g).into(), g.label_key().into()))
            .collect();
        controls.push(
            select("k:group", group_id(kind), options)
                .hint(self.message("Group by"))
                .action("k:group"),
        );
        // The same focus and per-lane pages survive switching between columns.
        let mut choices = vec![(
            "".to_string(),
            format!(
                "{} · {}",
                self.message("All columns"),
                columns.iter().map(Vec::len).sum::<usize>()
            ),
        )];
        for (i, entries) in columns.iter().enumerate() {
            let name = heading(kind, i);
            choices.push((
                name.to_string(),
                format!("{} · {}", self.message(name), entries.len()),
            ));
        }
        controls.push(
            select(
                "k:lane",
                board.focus.map(|i| heading(kind, i)).unwrap_or_default(),
                choices,
            )
            .hint(self.message("Show column"))
            .action("k:lane"),
        );
        let mut lanes = vec![];
        for (i, entries) in columns.into_iter().enumerate() {
            if !kind.visible(board.focus, board.hide_empty, i, entries.is_empty()) {
                continue;
            }
            let focused = board.focus == Some(i);
            let mut bar = vec![
                caption("h3", heading(kind, i)),
                text("small", entries.len().to_string()),
                named_tool(Tool::ColumnFocus { focused }, format!("k:focus-column:{i}")),
            ];
            if can_add(self, kind, i) {
                bar.push(named_tool(Tool::NewEntry, format!("k:add:{i}")));
            }
            let per = kind.per_page();
            let last = entries.len().saturating_sub(1) / per;
            let current = board.pages[i].min(last);
            let mut column = group(
                "lane",
                vec![group(
                    &format!("row lane-header tint-{}", kind.tint_index(i)),
                    bar,
                )],
            );
            let cards = entries
                .into_iter()
                .skip(current * per)
                .take(per)
                .map(|i| self.knowledge_card(i, visible, board.compact.unwrap_or_default()))
                .collect();
            column.children.push(group("lane-cards", cards));
            if last > 0 {
                column.children.push(row(vec![
                    command("Previous", format!("k:backward:{i}")).disabled(current == 0),
                    text("small", format!("{} / {}", current + 1, last + 1)),
                    command("Next", format!("k:forward:{i}")).disabled(current == last),
                ]));
            }
            lanes.push(column);
        }
        if lanes.is_empty() {
            lanes.push(caption("p", "No matches"));
        }
        group(
            "board-page",
            vec![
                group("row board-tools", controls),
                group(
                    if board.compact.is_none() {
                        "lanes auto-density"
                    } else {
                        "lanes"
                    },
                    lanes,
                ),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incompatible_defaults_do_not_create_confirmed_or_blocked_drafts() {
        let mut app = App {
            workspace: json!({"role":"viewer"}),
            ..Default::default()
        };
        app.board_action("k:add:1", "");
        assert!(app.modal.is_empty());
        app.workspace = json!({"role":"member"});
        app.board_action("k:add:0", "");
        assert!(app.modal.is_empty());
        app.board_action("k:group", "Quests");
        app.board_action("k:add:2", "");
        assert!(app.modal.is_empty());
        app.board_action("k:add:1", "");
        assert_eq!(app.get("n:progress"), "active");
        assert_eq!(app.get("n:category"), "Quest");
    }

    #[test]
    fn board_commands_keep_the_shared_label_and_glyph_after_each_action() {
        fn find<'a>(node: &'a Node, action: &str) -> Option<&'a Node> {
            if node.action == action {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, action))
        }
        let mut app = App::default();
        for (action, tool) in [
            ("k:compact", Tool::CardDensity { compact: false }),
            ("k:detailed", Tool::CardDensity { compact: true }),
            ("k:empty", Tool::EmptyColumns { hidden: false }),
            ("k:empty", Tool::EmptyColumns { hidden: true }),
            ("k:focus-column:0", Tool::ColumnFocus { focused: false }),
            ("k:focus-column:0", Tool::ColumnFocus { focused: true }),
        ] {
            let view = app.board_view(&[], &HashSet::new());
            let button = find(&view, action).expect("board action");
            let (name, glyph) = tool.presentation();
            assert_eq!(button.message, Some(name));
            assert_eq!(button.glyph, glyph.path());
            assert!(
                button
                    .class
                    .split_whitespace()
                    .any(|part| part == "tool-icon")
            );
            app.board_action(action, "");
        }
    }

    #[test]
    fn focus_survives_hiding_empty_lanes_and_clears_on_regroup() {
        let mut app = App::default();
        app.board_action("k:focus-column:2", "");
        app.board_action("k:empty", "");
        assert_eq!(app.knowledge.board.focus, Some(2));
        app.board_action("k:group", "Editorial");
        assert_eq!(app.knowledge.board.focus, None);
        assert_eq!(
            lane(Group::Status, &json!({"status":"contradiction"})),
            Some(1)
        );
        assert_eq!(
            lane(
                Group::Editorial,
                &json!({"kind":"knowledge","status":"contradiction"})
            ),
            Some(0)
        );
    }
}
