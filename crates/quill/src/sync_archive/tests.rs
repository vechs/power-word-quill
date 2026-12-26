use super::*;
use crate::store::{Feed, write};
use serde_json::json;
use std::fs;

struct Fixture {
    root: tempfile::TempDir,
    store: store::Library,
    campaign: Uuid,
    live: LiveSession,
    shared: Arc<dyn Library>,
}

impl Fixture {
    fn new() -> StorageResult<Self> {
        let root = tempfile::tempdir()?;
        let campaign = campaigns::create(root.path(), "The Glass Ferry", "Demo")?;
        let store = store::Library {
            folder: root.path().join(&campaign.name).join(".callnotes"),
        };
        archive::directory(&store.folder)?;
        let live = Arc::new(Mutex::new(None));
        let shared = library(root.path().to_owned(), Arc::clone(&live));
        Ok(Self {
            root,
            campaign: campaign.id,
            store,
            live,
            shared,
        })
    }
}

fn dialogue(session: Uuid, text: &str) -> StorageResult<store::Line> {
    Ok(serde_json::from_value(json!({
        "id":Uuid::new_v4(), "session":session, "sessionStart":100., "time":101.,
        "speaker":"Taylor", "actor":"Guide", "source":"Discord", "text":text,
        "originalText":"old words", "tag":"ic",
    }))?)
}

#[test]
fn live_corrections_notes_and_deletions_follow_the_private_archive() -> StorageResult<()> {
    let f = Fixture::new()?;
    let id = Uuid::new_v4();
    let key = format!("{}/{id}", f.campaign);
    let path = f.store.package(id)?;
    let index = f.store.folder.join("campaign.sqlite3");
    write(&path.join("recording-start.json"), &100.)?;
    *f.live.lock().expect("live") = Some((f.campaign, id));
    let initial = f.shared.catalog()?;
    assert!(initial.sessions[0].live);
    assert!(f.shared.transcript(&key)?.is_empty());

    let mut feed = Feed::open(&f.store, id)?;
    let line = dialogue(id, "A river")?;
    let hidden = dialogue(id, "Not shared")?;
    feed.speech(&line, f64::MAX)?;
    feed.speech(&hidden, f64::MAX)?;
    f.store.set_line_bin(&hidden, true)?;
    f.store.add_highlight(&line, 2..7)?;
    f.store
        .add_coloured_highlight(&line, 0..1, Some(9), Some("Clue"))?;
    f.store
        .add_coloured_highlight(&hidden, 0..1, Some(0), Some("Hidden note"))?;
    f.store.add_local_highlight(&line, 2..5)?;
    let current = f.shared.catalog()?;
    assert_ne!(current.sessions[0].revision, initial.sessions[0].revision);
    let opened = f.shared.transcript(&key)?;
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].actor.as_deref(), Some("Guide"));
    assert_eq!(opened[0].time, store::clock(101.));
    assert_eq!(opened[0].tag, "ic");
    assert_eq!(opened[0].notes.len(), 2);
    assert_eq!(opened[0].notes[0].text, "river");
    assert_eq!(opened[0].notes[0].colour, 0);
    assert_eq!(opened[0].notes[1].text, "A");
    assert_eq!(opened[0].notes[1].colour, 10);
    assert_eq!(current, f.shared.catalog()?);
    assert!(Arc::ptr_eq(&opened, &f.shared.transcript(&key)?));
    assert!(!index.exists());
    assert!(!f.store.feed_path(id).exists());

    let private = f
        .store
        .load(false)?
        .highlights
        .into_iter()
        .map(|(_, h)| h)
        .find(|h| h.note.as_deref() == Some("Clue"))
        .expect("private annotation");
    f.store
        .note_highlight(id, &private, "Clue", "Visible clue", false)?;
    assert!(
        f.store
            .note_highlight(id, &private, "Clue", "Stale", false)
            .is_err()
    );
    // A stale SQLite projection must not leak superseded dialogue or a quote.
    drop(storage::Index::open_session(&f.store.folder, id)?);
    feed.correct(line.id, json!({"text":"A boat", "actor":null, "tag":"ooc"}))?;
    assert!(f.shared.transcript(&key).is_err());
    *f.live.lock().expect("live") = None;
    archive::rename_session(&f.store.folder, id, "The crossing")?;
    let edited = f.shared.catalog()?;
    assert!(!edited.sessions[0].live);
    assert_eq!(edited.sessions[0].name, "The crossing");
    assert_ne!(edited.sessions[0].revision, current.sessions[0].revision);
    let revision = f.shared.transcript(&key)?;
    assert_eq!(revision[0].text, "A boat");
    assert_eq!(revision[0].notes.len(), 1);
    assert_eq!(revision[0].notes[0].text, "Visible clue");
    assert_eq!(revision[0].actor, None);
    assert_eq!(revision[0].tag, "ooc");
    archive::move_session(&f.store.folder, id, true)?;
    assert!(f.shared.transcript(&key).is_err());
    assert!(f.shared.catalog()?.sessions.is_empty());
    assert!(f.shared.transcript(&key).is_err());
    Ok(())
}

#[test]
fn only_registered_visible_sessions_are_accessible() -> StorageResult<()> {
    let f = Fixture::new()?;
    let id = Uuid::new_v4();
    let other = Uuid::new_v4();
    let key = format!("{}/{id}", f.campaign);
    let line = dialogue(id, "A ferry")?;
    archive::append_line(&f.store.folder, id, &serde_json::to_value(&line)?)?;
    assert!(f.shared.transcript(&key).is_err());
    assert_eq!(f.shared.catalog()?.sessions[0].id, key);
    assert_eq!(f.shared.transcript(&key)?[0].text, "A ferry");
    assert!(f.shared.transcript("../Bin").is_err());
    assert!(
        f.shared
            .transcript(&format!("{}/{other}", f.campaign))
            .is_err()
    );
    let second = f.store.package(other)?;
    write(&second.join("recording-start.json"), &999.)?;
    *f.live.lock().expect("live") = Some((f.campaign, id));
    assert_eq!(f.shared.catalog()?.sessions[0].id, key);
    assert!(
        f.shared
            .transcript(&format!("{}/{id}", Uuid::new_v4()))
            .is_err()
    );
    fs::rename(
        f.root.path().join(".call-notes-campaigns.json"),
        f.root.path().join("retired"),
    )?;
    assert!(f.shared.catalog()?.sessions.is_empty());
    assert!(f.shared.transcript(&key).is_err());
    Ok(())
}

#[test]
fn references_propagate_only_headings_and_activation() -> StorageResult<()> {
    let f = Fixture::new()?;
    assert!(f.shared.catalog()?.references.is_empty());
    let file = f.store.folder.join("References.json");
    let mut docs = json!([{
        "title":"Handbook", "vault":{"file":"private.md"},
        "sections":[{"heading":"The ferry", "body":"Private content"}]
    }]);
    write(&file, &docs)?;
    let catalog = f.shared.catalog()?;
    assert_eq!(
        catalog.references,
        [Reference {
            campaign_id: f.campaign.to_string(),
            campaign: "The Glass Ferry".to_owned(),
            name: "Handbook".to_owned(),
            active: true,
            articles: vec!["The ferry".to_owned()],
        }]
    );
    docs[0]["active"] = json!(false);
    write(&file, &docs)?;
    assert!(!f.shared.catalog()?.references[0].active);
    fs::remove_file(file)?;
    assert!(f.shared.catalog()?.references.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_inputs_cannot_be_shared() -> StorageResult<()> {
    let f = Fixture::new()?;
    let id = Uuid::new_v4();
    let package = f.store.package(id)?;
    write(&package.join("recording-start.json"), &100.)?;
    f.shared.catalog()?;
    let hidden = package.join("private");
    fs::write(&hidden, "[]")?;
    std::os::unix::fs::symlink(&hidden, package.join("highlights.json"))?;
    assert!(
        f.shared
            .transcript(&format!("{}/{id}", f.campaign))
            .is_err()
    );
    assert!(f.shared.catalog().is_err());
    fs::remove_file(package.join("highlights.json"))?;
    std::os::unix::fs::symlink(&hidden, f.store.folder.join("References.json"))?;
    assert!(f.shared.catalog().is_err());
    Ok(())
}

#[test]
fn same_session_id_in_different_campaigns_remains_isolated_across_live_switches()
-> StorageResult<()> {
    let f = Fixture::new()?;
    let id = Uuid::new_v4();
    let key = format!("{}/{id}", f.campaign);
    let first = dialogue(id, "A ferry")?;
    archive::append_line(&f.store.folder, id, &serde_json::to_value(first)?)?;
    let old = f.shared.catalog()?;
    assert_eq!(old.id, "desktop");
    assert_eq!(old.name, "Power Word Quill");
    assert_eq!(old.sessions.len(), 1);

    let next = campaigns::create(f.root.path(), "Skyward", "Demo")?;
    let other_key = format!("{}/{id}", next.id);
    assert_eq!(old, f.shared.catalog()?);
    let other = f.root.path().join(&next.name).join(".callnotes");
    archive::directory(&other)?;
    let second = dialogue(id, "A balloon")?;
    archive::append_line(&other, id, &serde_json::to_value(second)?)?;
    write(
        &other.join("References.json"),
        &json!([{"title":"Weather", "sections":[]}]),
    )?;
    *f.live.lock().expect("live") = Some((next.id, id));
    let catalog = f.shared.catalog()?;
    assert_eq!(catalog.sessions.len(), 2);
    assert_eq!(catalog.sessions[0].id, other_key);
    assert!(catalog.sessions[0].live);
    assert!(!catalog.sessions[1].live);
    assert_eq!(catalog.references[0].campaign_id, next.id.to_string());
    assert_eq!(catalog.references[0].campaign, "Skyward");
    assert_eq!(f.shared.transcript(&key)?[0].text, "A ferry");
    assert_eq!(f.shared.transcript(&other_key)?[0].text, "A balloon");
    assert!(
        f.shared
            .transcript(&format!("{}/../{id}", next.id))
            .is_err()
    );
    *f.live.lock().expect("live") = Some((f.campaign, id));
    let switched = f.shared.catalog()?;
    assert_eq!(switched.sessions[0].id, key);
    assert_eq!(switched.sessions[0].campaign, "The Glass Ferry");
    assert!(switched.sessions[0].live);
    assert!(!switched.sessions[1].live);

    archive::move_session(&other, id, true)?;
    assert!(f.shared.transcript(&other_key).is_err());
    assert_eq!(f.shared.catalog()?.sessions.len(), 1);
    assert_eq!(f.shared.transcript(&key)?[0].text, "A ferry");
    Ok(())
}
