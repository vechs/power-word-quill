use super::*;
const SAMPLE: &str = include_str!("../../quill_server/web/demo/lantern-coast.json");

#[test]
fn shares_selection_across_tabs_and_hosts() -> Result<(), &'static str> {
    let mut view = Knowledge::from_json(SAMPLE)?;
    assert_eq!(view.visible_count(), 13);
    let id = view.selected_id().ok_or("Missing selection")?.to_owned();
    for tab in Tab::ALL {
        view.set_tab(Tab::parse(&tab.as_str().to_lowercase()).ok_or("Invalid tab")?);
        assert_eq!(view.tab(), tab);
        assert_eq!(view.selected_id(), Some(id.as_str()));
    }
    view.set_search("  glasswing ");
    assert_eq!(view.visible_count(), 1);
    assert!(!view.focus(&id));
    view.set_search("missing-title-xyz");
    assert_eq!(view.selected_id(), None);
    view.set_search("");
    assert!(view.focus(&id));
    Ok(())
}

#[test]
fn validates_links_and_drops_private_fields() -> Result<(), &'static str> {
    let input = r#"{"campaign":"One","items":[{"id":"1","title":"A","related":["1","2","3","2"],"secrets":[{"text":"private"}]},{"id":"2","title":"B"}]}"#;
    let mut view = Knowledge::from_json(input)?;
    assert_eq!(view.snapshot.items[0].related, ["2"]);
    view.set_search("private");
    assert_eq!(view.visible_count(), 0);
    assert!(Knowledge::from_json(&input.replace("\"id\":\"2\"", "\"id\":\"1\"")).is_err());
    Ok(())
}

#[test]
fn edits_are_scoped_to_one_instance() -> Result<(), &'static str> {
    let mut view = Knowledge::from_json(SAMPLE)?;
    assert!(!view.save("unknown", "One", ""));
    assert!(!view.save("", " ", "No title"));
    assert!(view.save("", "One", "First draft"));
    let id = view.selected_id().ok_or("Missing draft")?.to_owned();
    assert!(view.save(&id, "Two", "Updated draft"));
    assert_eq!(view.visible_count(), 14);
    assert!(!Knowledge::from_json(SAMPLE)?.focus(&id));
    Ok(())
}

#[test]
fn graph_stays_inside_visible_nodes() -> Result<(), &'static str> {
    let mut view = Knowledge::from_json(SAMPLE)?;
    let selected = view.selected;
    let links = view.connections();
    let next = *links.first().ok_or("Isolated hub")?;
    assert!(view.follow(next));
    assert_eq!(view.selected, Some(next));
    assert!(view.back());
    assert_eq!(view.selected, selected);
    assert!(view.follow(next));
    view.set_search("glasswing");
    assert!(!view.back());
    assert!(view.connections().is_empty());
    Ok(())
}

#[test]
fn story_order_and_explicit_temporary_transfer() -> Result<(), &'static str> {
    let mut view = Knowledge::from_json(SAMPLE)?;
    let dates = view.timeline();
    assert!(dates.len() < view.visible_count());
    view.reverse_timeline();
    assert_eq!(dates.last(), view.timeline().first());
    let source = view.selected_id().ok_or("Missing selection")?.to_owned();
    view.request_edit(false);
    assert_eq!(view.editor_request().map(|r| r.0), Some(source.as_str()));
    assert!(!view.copy_selected(&source));
    view.cancel_edit();
    assert!(!view.copy_selected("stale"));
    assert!(view.copy_selected(&source));
    assert_ne!(view.selected_id(), Some(source.as_str()));
    assert_eq!(view.connections().len(), 1);
    assert_eq!(view.timeline().len(), dates.len());
    Ok(())
}

#[test]
fn read_only_disables_commands_and_cancels_pending_drafts() -> Result<(), &'static str> {
    let mut view = Knowledge::from_json(SAMPLE)?;
    let source = view.selected_id().ok_or("Missing selection")?.to_owned();
    view.set_tab(Tab::Transfer);
    view.request_edit(false);
    assert!(view.editor_request().is_some());
    view.set_read_only(true);
    assert!(view.is_read_only());
    assert_eq!(view.tab(), Tab::Journal);
    assert!(view.editor_request().is_none());
    assert!(!view.available_tabs().any(|tab| tab == Tab::Transfer));
    view.set_tab(Tab::Transfer);
    assert_eq!(view.tab(), Tab::Journal);
    view.request_edit(false);
    assert!(view.editor_request().is_none());
    view.request_edit(true);
    assert!(view.editor_request().is_none());
    assert!(!view.save(&source, "Late edit", ""));
    assert!(!view.save("", "New", ""));
    assert!(!view.copy_selected(&source));
    assert_eq!(view.visible_count(), 13);
    view.set_tab(Tab::Graph);
    assert_eq!(view.tab(), Tab::Graph);
    view.set_read_only(false);
    assert!(view.copy_selected(&source));
    Ok(())
}

#[test]
fn result_positions_track_edits_copies_and_sort_at_scale() -> Result<(), &'static str> {
    let mut view = Knowledge::from_snapshot(Snapshot {
        campaign: "test".to_owned(),
        items: (0..10000)
            .map(|i| Entry {
                id: i.to_string(),
                title: format!("Item {i}"),
                status: "confirmed".into(),
                event_date: format!("2026-04-{:02}", i % 20 + 1),
                ..Entry::default()
            })
            .collect(),
    })?;
    view.set_search("Item 999");
    assert_eq!(view.visible_count(), 11);
    assert_eq!(view.lanes[0], view.results);
    assert!(view.focus("9999"));
    assert_eq!(view.timeline().last(), Some(&9999));
    view.reverse_timeline();
    assert_eq!(view.timeline().first(), Some(&999));
    assert!(view.copy_selected("9999"));
    assert_eq!(view.connections(), vec![9999]);
    assert_eq!(view.visible_count(), 12);
    assert_eq!(view.dates.len(), 11);
    assert_eq!(view.lanes[2].len(), 1);
    assert!(view.focus("9999"));
    assert_eq!(view.connections(), vec![10000]);
    assert!(view.save("9999", "Changed", ""));
    assert_eq!(view.visible_count(), 10001);
    view.set_search("changed");
    assert_eq!(view.results, [9999]);
    assert!(view.connections().is_empty());
    assert!(!view.focus("999"));
    view.set_search("nothing");
    assert!(view.dates.is_empty());
    assert!(view.lanes.iter().all(Vec::is_empty));
    Ok(())
}

#[test]
fn server_and_direct_projection_must_be_unambiguous() -> Result<(), &'static str> {
    let wrapped = format!(r#"{{"format":1,"sample":{SAMPLE}}}"#);
    assert_eq!(Knowledge::from_json(&wrapped)?.visible_count(), 13);
    let ambiguous = format!(r#"{{"sample":{SAMPLE},"campaign":"Other","items":[]}}"#);
    assert!(Knowledge::from_json(&ambiguous).is_err());
    assert!(Knowledge::from_json(r#"{"campaign":"Missing"}"#).is_err());
    Ok(())
}
