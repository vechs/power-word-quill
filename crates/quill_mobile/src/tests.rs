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

fn live() -> Reader {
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
    assert_eq!(standard.colour(0), QUILL);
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
