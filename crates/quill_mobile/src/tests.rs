//! Synthetic snapshots exercise transitions without a radio, server or real campaign.
use super::*;
use quill_sync::{Catalog, Line, Reference};

fn state() -> ClientState {
    let catalog = Catalog {
        sessions: vec![
            Session {
                id: "s1".into(),
                name: "Dawn".into(),
                campaign: "North".into(),
                campaign_id: "a".into(),
                live: true,
                ..Session::default()
            },
            Session {
                id: "s2".into(),
                name: "Dawn".into(),
                campaign: "South".into(),
                campaign_id: "b".into(),
                ..Session::default()
            },
        ],
        references: vec![Reference {
            name: "Cities".into(),
            campaign: "West".into(),
            campaign_id: "c".into(),
            ..Reference::default()
        }],
        ..Catalog::default()
    };
    ClientState {
        paired: true,
        catalog: Some(catalog),
        ..ClientState::default()
    }
}

fn line(id: &str) -> Line {
    Line {
        id: id.into(),
        ..Line::default()
    }
}

pub(super) fn live() -> Reader {
    let mut reader = Reader::new(Preferences::default());
    let mut update = state();
    reader.apply(Arc::new(update.clone()));
    assert_eq!(reader.page, Page::Campaigns);
    reader.campaign = Some("a".into());
    reader.goto(Page::Sessions);
    reader.opening = Some("s1".into());
    update.session = Some("s1".into());
    update.status = Status::Connected;
    update.lines = Arc::new(vec![line("x"), line("y"), line("z")]);
    reader.apply(Arc::new(update));
    assert_eq!(reader.page, Page::Transcript);
    reader
}

#[test]
fn sessions_are_scoped_even_with_identical_names_and_no_sessions() {
    let mut reader = live();
    assert_eq!(reader.session().map(|s| s.id.as_str()), Some("s1"));
    reader.campaign = Some("b".into());
    assert!(reader.session().is_none());
    assert_eq!(reader.campaign_name().map(String::as_str), Some("South"));
    reader.campaign = Some("c".into());
    assert_eq!(reader.campaign_name().map(String::as_str), Some("West"));
    let mut update = state();
    update.catalog.as_mut().expect("catalog").references.clear();
    reader.apply(Arc::new(update));
    assert_eq!(reader.page, Page::Campaigns);
    assert!(reader.campaign.is_none());
}

#[test]
fn preserves_anchor_across_live_corrections_while_reading_older_lines() {
    let mut reader = live();
    assert!(reader.transcript.is_following_tail());
    reader.goto(Page::Highlights);
    reader.reveal(1);
    assert!(!reader.transcript.is_following_tail());
    let mut update = reader.state.as_ref().clone();
    update.lines = Arc::new(vec![
        line("before"),
        line("x"),
        line("y"),
        line("z"),
        line("new"),
    ]);
    reader.apply(Arc::new(update));
    assert_eq!(reader.transcript.item_count(), 5);
    assert_eq!(reader.selected.as_deref(), Some("y"));
    assert_eq!(reader.transcript.logical_scroll_top().item_ix, 2);
    assert_eq!(reader.page, Page::Transcript);
}

#[test]
fn forget_or_removed_highlight_closes_the_sheet_and_drops_content() {
    let mut reader = live();
    reader.dialog = Some(Dialog::Colour("lost".into()));
    let mut update = reader.state.as_ref().clone();
    update.lines = Arc::new(vec![line("y")]);
    reader.apply(Arc::new(update));
    assert!(reader.dialog.is_none());
    reader.dialog = Some(Dialog::Forget);
    reader.apply(Arc::default());
    assert_eq!(reader.transcript.item_count(), 0);
    assert_eq!(reader.page, Page::Sync);
    assert!(reader.dialog.is_none());
}

#[test]
fn drawer_ignores_vertical_scroll_and_short_or_unrelated_gestures() {
    let mut reader = live();
    assert!(!reader.swipe(TouchPhase::Started, 40., 0.));
    assert!(!reader.swipe(TouchPhase::Started, 160., 100.));
    assert!(reader.swipe(TouchPhase::Started, 42., 20.));
    assert!(!reader.swipe(TouchPhase::Ended, 42., 0.));
    assert!(!reader.drawer);
    assert!(reader.swipe(TouchPhase::Started, 42., 20.));
    assert!(reader.swipe(TouchPhase::Moved, 42., 44.));
    assert!(reader.drawer);
    assert!(reader.swipe(TouchPhase::Started, 204., -50.));
    assert!(!reader.drawer);
    reader.dialog = Some(Dialog::Forget);
    assert!(!reader.swipe(TouchPhase::Started, 10., 120.));
}

#[test]
fn sticky_note_numbers_match_the_desktop_in_every_display_profile() {
    let standard = Preferences::decode(0);
    assert_eq!(standard, Preferences::default());
    assert_eq!(standard.colour(0), colours().secondary);
    assert_eq!(standard.colour(1), 0xffcf45);
    assert_eq!(standard.colour(10), 0x97cb48);
    for profile in 0..5 {
        let bits = (1 << 16) | (profile << 8) | 4;
        let prefs = Preferences::decode(bits);
        assert!(!prefs.follow);
        assert_eq!(prefs.text_size(), 24.);
        assert_eq!(prefs.encode(), bits);
        assert_eq!(
            (1..=10)
                .map(|n| prefs.colour(n))
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            10
        );
    }
}

#[test]
fn library_context_tracks_the_visible_data_and_workspace_even_when_offline() {
    let mut reader = live();
    assert_eq!(
        reader.library_label().as_deref(),
        Some("Paired desktop · Connected")
    );
    assert_eq!(reader.campaign_label().as_deref(), Some("North"));
    reader.remote = true;
    Arc::make_mut(&mut reader.state).loading = true;
    assert_eq!(
        reader.library_label().as_deref(),
        Some("PWQ Server · Downloading")
    );
    let update = Arc::make_mut(&mut reader.state);
    update.workspace = Some(quill_sync::Workspace {
        id: "id".into(),
        name: "Night watch".into(),
        role: "player".into(),
        user_id: "uid".into(),
        display_name: None,
        username: String::new(),
    });
    update.status = Status::Offline;
    assert_eq!(
        reader.library_label().as_deref(),
        Some("PWQ Server · Offline")
    );
    assert_eq!(
        reader.campaign_label().as_deref(),
        Some("North · Night watch")
    );
    reader.campaign = None;
    reader.goto(Page::Knowledge);
    assert_eq!(reader.library_label().as_deref(), Some("On this phone"));
    assert_eq!(reader.campaign_label(), None);
    reader.goto(Page::Sync);
    assert!(reader.library_label().is_none());
}

#[test]
fn back_retraces_session_tools_and_settings_without_moving_the_transcript_anchor() {
    let mut reader = live();
    reader.goto(Page::Knowledge);
    reader.goto(Page::Highlights);
    reader.reveal(1);
    reader.goto(Page::Settings);
    reader.goto(Page::Settings);
    assert_eq!(reader.returns.len(), 3);
    for expected in [
        Page::Transcript,
        Page::Highlights,
        Page::Knowledge,
        Page::Sessions,
    ] {
        assert!(reader.back());
        assert_eq!(reader.page, expected);
        assert_eq!(reader.selected.as_deref(), Some("y"));
    }
    assert!(reader.returns.is_empty());
}

#[test]
fn back_from_a_drawer_page_does_not_loop_between_a_tool_and_the_transcript() {
    let mut reader = live();
    reader.goto(Page::Actors);
    for expected in [Page::Transcript, Page::Sessions, Page::Campaigns] {
        assert!(reader.back());
        assert_eq!(reader.page, expected);
    }
    assert!(!reader.back());
}

#[test]
fn back_cannot_restore_a_session_after_revocation_or_switching_libraries() {
    let mut reader = live();
    reader.goto(Page::Settings);
    let mut update = state();
    update.catalog.as_mut().expect("catalog").sessions.remove(0);
    reader.apply(Arc::new(update));
    assert_eq!(reader.page, Page::Campaigns);
    assert!(!reader.back());
    let mut reader = live();
    reader.goto(Page::Settings);
    reader.goto(Page::Server);
    assert!(reader.returns.is_empty());
    reader.back();
    assert_eq!(reader.page, Page::Sync);
}

#[test]
fn switching_library_clears_selected_session_and_navigation() {
    let mut reader = live();
    reader.goto(Page::Highlights);
    reader.reveal(1);
    reader.goto(Page::Server);
    assert_eq!(reader.connection(), Page::Server);
    assert!(reader.campaign.is_none());
    assert!(reader.selected.is_none());
    assert!(reader.session().is_none());
    assert_eq!(reader.transcript.item_count(), 0);
    assert!(reader.state.lines.is_empty());
    reader.goto(Page::Sync);
    assert_eq!(reader.connection(), Page::Sync);
}

/// Fixed synthetic workload. Snapshot construction and disposal are intentionally
/// outside the UI measurement. The host cannot report Android frame times.
#[test]
#[ignore = "explicit synthetic mobile performance run"]
fn mobile_reader_benchmark() {
    use std::time::Instant;
    fn report(name: &str, rows: usize, mut samples: Vec<u128>) {
        samples.sort_unstable();
        let percentile = |p: usize| samples[(samples.len() * p).div_ceil(100) - 1];
        println!(
            "{}",
            serde_json::json!({"task":name,"rows":rows,"samples":samples.len(),
            "debug_assertions":cfg!(debug_assertions),"median_ns":percentile(50),"p95_ns":percentile(95)})
        );
    }
    for rows in [1_000, 10_000] {
        let mut reader = live();
        let mut snapshot = reader.state.as_ref().clone();
        snapshot.lines = Arc::new(
            (0..rows)
                .map(|i| Line {
                    id: i.to_string(),
                    speaker: format!("Speaker {}", i % 6),
                    text: format!("The harbour light flickers under the stars. Line {i}."),
                    actor: Some(format!("Actor {}", i % 16)),
                    tag: "ic".into(),
                    microphone: None,
                    time: "11:42".into(),
                    notes: if i % 20 == 0 {
                        vec![Note {
                            id: format!("note-{i}"),
                            text: "Clue".into(),
                            colour: 2,
                        }]
                    } else {
                        vec![]
                    },
                })
                .collect(),
        );
        reader.apply(Arc::new(snapshot));
        let mut jumps = Vec::new();
        let mut edits = Vec::new();
        let mut appends = Vec::new();
        for i in 0..40 {
            let index = (i * 131 + rows / 2) % rows;
            let start = Instant::now();
            reader.reveal(index);
            jumps.push(start.elapsed().as_nanos());
            assert_eq!(reader.transcript.logical_scroll_top().item_ix, index);
            for append in [false, true] {
                let old = Arc::clone(&reader.state);
                let mut next = old.as_ref().clone();
                let lines = Arc::make_mut(&mut next.lines);
                if append {
                    lines.push(line(&format!("tail-{i}")));
                } else {
                    lines[index / 2].text.push('!');
                }
                let next = Arc::new(next);
                let start = Instant::now();
                reader.apply(next);
                let elapsed = start.elapsed().as_nanos();
                if append {
                    appends.push(elapsed);
                } else {
                    edits.push(elapsed);
                }
                assert_eq!(reader.transcript.logical_scroll_top().item_ix, index);
                assert_eq!(reader.transcript.item_count(), reader.state.lines.len());
                drop(old);
            }
        }
        report("jump", rows, jumps);
        report("correct_before_anchor", rows, edits);
        report("append", rows, appends);
    }
}

#[test]
fn insert_remove_and_replace_preserve_an_anchor_in_the_unchanged_suffix() {
    let mut reader = live();
    reader.reveal(1);
    reader.transcript.scroll_to(ListOffset {
        item_ix: 1,
        offset_in_item: px(6.),
    });
    for (ids, position) in [
        (&["x", "b", "y", "z"][..], 2),
        (&["y", "z"], 0),
        (&["d", "e", "y", "z"], 2),
        (&["x", "y", "z"], 1),
    ] {
        let mut update = reader.state.as_ref().clone();
        update.lines = Arc::new(ids.iter().map(|id| line(id)).collect());
        reader.apply(Arc::new(update));
        let anchor = reader.transcript.logical_scroll_top();
        assert_eq!(reader.transcript.item_count(), ids.len());
        assert_eq!(anchor.item_ix, position);
        assert_eq!(anchor.offset_in_item, px(6.));
        assert_eq!(reader.state.lines[anchor.item_ix].id, "y");
    }
}

#[test]
fn account_menu_never_forgets_a_paired_desktop() {
    let mut reader = live();
    reader.account_open = true;
    assert!(reader.back());
    assert_eq!(reader.page, Page::Transcript);
    assert!(!reader.account_open);
    reader.account_action(true);
    assert!(reader.remote);
    assert_eq!(reader.page, Page::Server);
    assert!(reader.dialog.is_none());
    let workspace = serde_json::from_str::<quill_sync::Workspace>(
        r#"{"id":"test","name":"Coast","role":"owner","username":"robin","display_name":"Robin Lark"}"#,
    ).expect("server workspace");
    Arc::make_mut(&mut reader.state).workspace = Some(workspace);
    assert_eq!(Reader::profile_name(&reader.state), Some("Robin Lark"));
    Arc::make_mut(&mut reader.state)
        .workspace
        .as_mut()
        .expect("workspace")
        .display_name = None;
    assert_eq!(Reader::profile_name(&reader.state), Some("robin"));
    reader.account_action(true);
    assert!(matches!(reader.dialog, Some(Dialog::Forget)));
}

#[test]
fn campaign_menu_dismisses_before_navigation_and_personal_clears_session() {
    let mut reader = live();
    reader.open_campaign_menu();
    assert!(reader.campaign_open);
    assert!(!reader.swipe(TouchPhase::Started, 0., 32.));
    assert!(reader.back());
    assert!(!reader.campaign_open);
    assert_eq!(reader.page, Page::Transcript);
    reader.open_campaign_menu();
    reader.open_personal();
    assert!(!reader.campaign_open);
    assert!(reader.campaign.is_none() && reader.session().is_none());
    assert_eq!(reader.page, Page::Knowledge);
    assert_eq!(reader.library_label().as_deref(), Some("On this phone"));
}

#[test]
fn switching_workspaces_invalidates_the_open_menu_even_for_matching_campaign_ids() {
    let mut reader = live();
    reader.remote = true;
    reader.goto(Page::Settings);
    reader.open_campaign_menu();
    let mut update = state();
    update.workspace = Some(
        serde_json::from_str(r#"{"id":"another","name":"Coast","role":"player"}"#)
            .expect("workspace"),
    );
    update.account_id = "new-scope".into();
    reader.apply(Arc::new(update));
    assert_eq!(reader.page, Page::Campaigns);
    assert!(reader.campaign.is_none());
    assert!(reader.returns.is_empty());
    assert!(!reader.campaign_open);
}

#[test]
fn primary_tabs_resume_only_an_authorised_session_in_the_selected_campaign() {
    let mut reader = live();
    reader.reveal(1);
    reader.library_tab(true);
    assert_eq!(reader.page, Page::Knowledge);
    reader.resume_sessions();
    assert_eq!(reader.page, Page::Transcript);
    assert_eq!(reader.selected.as_deref(), Some("y"));
    reader.library_tab(false);
    reader.campaign = Some("b".into());
    reader.resume_sessions();
    assert_eq!(reader.page, Page::Sessions);
    assert!(reader.session().is_none());
}
