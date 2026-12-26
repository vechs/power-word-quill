use super::*;
use crate::search::Query;
use serde_json::json;
use std::collections::HashSet;

fn speech(session: Uuid, id: Uuid, seq: usize, time: i64) -> Value {
    json!({"lineID":id, "record":{"type":"speech","seq":seq},"line":{
        "id":id,"session":session,"time":time,"sessionStart":0,"speaker":"Alex","text":"harbour",
        "source":"Discord","actor":null,
        "words":[{"text":"harbour","start_ms":10,"end_ms":300,"confidence":0.5}]
    }})
}
fn append(path: &Path, row: &Value) -> StorageResult<()> {
    archive::append(path, format!("{row}\n").as_bytes(), true)
}
fn check(folder: &Path) -> StorageResult<()> {
    let idx = Index::open(folder)?;
    assert_eq!(idx.load(None)?, archive::load(folder)?);
    Ok(())
}

#[test]
fn review_anchor_requires_visibility_and_a_clear_gap_in_the_same_session() -> StorageResult<()> {
    let temp = tempfile::tempdir()?;
    let folder = temp.path();
    let session = Uuid::new_v4();
    let package = archive::prepare_package(folder, session)?;
    let path = package.join("feed-journal.jsonl");
    let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    append(&path, &speech(session, a, 1, 1))?;
    append(&path, &speech(session, b, 2, 5))?;
    let gap = Some((b, 5.));
    {
        let index = Index::open_session(folder, session)?;
        assert_eq!(
            index.review_anchor(session, a, gap)?.expect("visible")["words"][0]["text"],
            "harbour"
        );
        assert!(index.review_anchor(session, a, Some((b, 4.)))?.is_none());
        assert!(index.review_anchor(Uuid::new_v4(), a, None).is_err());
    }
    let bin = package.join("binned-entries.json");
    archive::write_json(&bin, &json!([b]))?;
    assert!(Index::open_session(folder, session)?
        .review_anchor(session, a, gap)?
        .is_none());
    append(&path, &speech(session, c, 3, 3))?;
    archive::write_json(&bin, &json!([c]))?;
    let index = Index::open_session(folder, session)?;
    assert!(index.review_anchor(session, a, gap)?.is_none());
    assert!(index.review_anchor(session, a, None)?.is_some());
    assert!(index.review_anchor(session, c, None)?.is_none());
    Ok(())
}

#[test]
fn incremental_rows_words_search_and_partial_tail_match_replay() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let sid = Uuid::new_v4();
    let package = archive::prepare_package(folder, sid)?;
    let path = package.join("feed-journal.jsonl");
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    append(&path, &speech(sid, first, 1, 1))?;
    check(folder)?;
    let record = speech(sid, second, 2, 2).to_string();
    archive::append(&path, &record.as_bytes()[..8], false)?;
    check(folder)?;
    archive::append(&path, format!("{}\n", &record[8..]).as_bytes(), false)?;
    append(
        &path,
        &json!({"lineID":first,"record":{"type":"correction","ref":1,"seq":3,"tag":"ic","actor":"Mara"}}),
    )?;
    check(folder)?;
    {
        let idx = Index::open_session(folder, sid)?;
        let page = idx.page(None, 1, 1)?;
        assert_eq!(page[0]["id"], json!(second));
        assert!(page[0].get("words").is_none());
        assert_eq!(page[0]["indexedConfidence"], 0.5);
        assert_eq!(idx.words(sid, first, "harbour")?[0].start_ms, 10);
        let batch = idx.words_batch(&[second, first])?;
        assert_eq!(batch[&first], idx.words(sid, first, "harbour")?);
        assert_eq!(batch[&second], idx.words(sid, second, "harbour")?);
        assert!(idx.words_batch(&[first, Uuid::new_v4()]).is_err());
        assert!(idx.page(Some(Uuid::new_v4()), 0, 1).is_err());
        let query = Query::parse("actor:Mara AND tag:ic AND harbour").expect("query");
        assert_eq!(
            idx.candidates(&query, None, None)?,
            Some(HashSet::from([first]))
        );
    }
    append(
        &path,
        &json!({"lineID":first,"record":{"type":"correction","ref":1,"seq":4,"text":"beacon","actor":null}}),
    )?;
    check(folder)?;
    {
        let idx = Index::open(folder)?;
        assert!(idx.words(sid, first, "harbour").is_err());
        assert!(idx.words(sid, first, "beacon")?.is_empty());
        let query = Query::parse("harbour").expect("query");
        assert_eq!(
            idx.candidates(&query, None, None)?,
            Some(HashSet::from([second]))
        );
    }
    // Even an apparent append may include a same-size change to earlier bytes.
    let edited = fs::read_to_string(&path)?.replace("beacon", "signal");
    fs::write(&path, &edited)?;
    append(&path, &speech(sid, Uuid::new_v4(), 5, 3))?;
    check(folder)?;
    fs::write(&path, &edited)?;
    check(folder)?;
    fs::remove_file(folder.join(DATABASE))?;
    check(folder)?;
    assert_eq!(fs::read_to_string(path)?, edited);
    Ok(())
}

#[test]
fn scoped_refresh_preserves_manual_order_and_metadata_across_bin_moves() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = &tmp.path().join(".callnotes");
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let package = archive::prepare_package(folder, a)?;
    let path = package.join("feed-journal.jsonl");
    let first = Uuid::new_v4();
    let manual = Uuid::new_v4();
    append(&path, &speech(a, first, 1, 1))?;
    archive::append_line(folder, b, &speech(b, Uuid::new_v4(), 1, 2)["line"])?;
    check(folder)?;
    let mut insertion = speech(a, manual, 2, 10);
    insertion["record"] =
        json!({"type":"correction","seq":2,"manual":1,"after":1,"after_type":"seq"});
    append(&path, &insertion)?;
    check(folder)?;
    archive::rename_session(folder, a, "Voyage")?;
    archive::write_json(
        &package.join("highlights.json"),
        &json!([{"lineID":manual,"colour":2}]),
    )?;
    archive::write_json(&package.join("binned-entries.json"), &json!([first]))?;
    {
        let index = Index::open_session(folder, a)?;
        assert_eq!(index.sessions()?[0]["name"], "Voyage");
        assert_eq!(index.load(None)?.len(), 2);
        let rows = index.directory()?;
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].id, rows[1].id), (first, manual));
        assert_eq!(index.binned_entries()?, index.page(None, 0, 1)?);
        let mut dialogue = Vec::new();
        index.visit_dialogue(|session, id, text| {
            dialogue.push((session, id, text.to_owned()));
            Ok(())
        })?;
        assert_eq!(dialogue, vec![(a, manual, "harbour".to_owned())]);
        let q = Query::parse("has:highlight colour:red").expect("query");
        assert_eq!(
            index.candidates(&q, None, None)?,
            Some(HashSet::from([manual]))
        );
        let mut visible = Vec::new();
        index.visit_matches(None, |data, _| {
            visible.push(serde_json::from_str::<Value>(data)?);
            Ok(())
        })?;
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0]["id"], json!(manual));
    }
    check(folder)?;
    {
        let index = Index::snapshot(folder)?;
        let rows = index.directory()?;
        // The insertion follows its anchor despite the later timestamp.
        assert_eq!(rows[1].id, manual);
        assert_eq!(rows[2].session, b);
        assert_eq!(index.binned_entries()?, index.page(None, 0, 1)?);
        let page = index.page(None, 0, 2)?;
        assert_eq!(
            index.entries_by_id(&[manual, first, manual])?,
            vec![page[1].clone(), page[0].clone(), page[1].clone()]
        );
    }
    archive::write_json(&package.join("removed-entries.json"), &json!([first]))?;
    check(folder)?;
    archive::move_session(folder, a, true)?;
    check(folder)?;
    assert_eq!(Index::open(folder)?.load(None)?.len(), 1);
    archive::move_session(folder, a, false)?;
    check(folder)?;
    Ok(())
}

#[test]
fn unavailable_or_corrupt_cache_never_replaces_the_archive() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let sid = Uuid::new_v4();
    archive::append_line(folder, sid, &speech(sid, Uuid::new_v4(), 1, 1)["line"])?;
    let db = folder.join(DATABASE);
    fs::write(&db, b"corrupt cache")?;
    check(folder)?;
    let conn = Connection::open(&db)?;
    conn.execute_batch("BEGIN EXCLUSIVE")?;
    assert_eq!(load(folder, None)?, archive::load(folder)?);
    drop(conn);
    fs::remove_file(&db)?;
    Connection::open(&db)?.execute_batch("CREATE TABLE unrelated(id INTEGER);")?;
    let before = fs::read(&db)?;
    assert!(Index::open(folder).is_err());
    assert_eq!(load(folder, None)?, archive::load(folder)?);
    assert_eq!(fs::read(&db)?, before);
    Ok(())
}

#[test]
fn invalid_complete_record_rolls_back_and_cannot_serve_old_rows() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let sid = Uuid::new_v4();
    let path = archive::prepare_package(folder, sid)?.join("feed-journal.jsonl");
    append(&path, &speech(sid, Uuid::new_v4(), 1, 1))?;
    check(folder)?;
    let original = fs::read(&path)?;
    append(&path, &speech(sid, Uuid::new_v4(), 2, 2))?;
    archive::append(&path, b"{broken}\n", false)?;
    assert!(Index::open(folder).is_err());
    assert!(load(folder, None).is_err());
    fs::write(&path, original)?;
    check(folder)
}

#[test]
fn legacy_merges_fall_back_only_when_cross_session_inference_is_required() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let source = Uuid::new_v4();
    let merged = Uuid::new_v4();
    let origin = Uuid::new_v4();
    let copy = Uuid::new_v4();
    archive::append_line(folder, source, &speech(source, origin, 1, 1)["line"])?;
    let package = archive::prepare_package(folder, merged)?;
    archive::write_json(
        &package.join("merged-session.json"),
        &json!({"name":"Together"}),
    )?;
    let mut line = speech(merged, copy, 1, 1)["line"].take();
    line["audioSessionID"] = json!(source);
    archive::append_line(folder, merged, &line)?;
    assert!(Index::open(folder).is_err());
    assert!(Index::snapshot(folder).is_err());
    assert_eq!(load(folder, None)?, archive::load(folder)?);
    assert_eq!(Index::open_session(folder, merged)?.load(None)?, vec![line]);
    Ok(())
}

// Reject any rebuild of the existing session, even if it would result in
// identical values. Both a new session and ordinary appends must still work.
#[test]
fn growth_leaves_previous_sessions_and_existing_speech_rows_in_place() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let old = Uuid::new_v4();
    let new = Uuid::new_v4();
    let path = archive::prepare_package(folder, old)?.join("feed-journal.jsonl");
    let first = Uuid::new_v4();
    append(&path, &speech(old, first, 1, 1))?;
    check(folder)?;
    Connection::open(folder.join(DATABASE))?.execute_batch(
        "CREATE TRIGGER forbid_rebuild BEFORE DELETE ON sessions
           BEGIN SELECT RAISE(ABORT,'unexpected replay'); END;
         CREATE TRIGGER forbid_reinsert BEFORE DELETE ON entries
           BEGIN SELECT RAISE(ABORT,'unexpected reinsert'); END;",
    )?;
    archive::append_line(folder, new, &speech(new, Uuid::new_v4(), 1, 5)["line"])?;
    assert_eq!(Index::open_session(folder, new)?.load(None)?.len(), 1);
    let hits = Index::open(folder)?
        .candidates(&Query::parse("harbour").expect("query"), None, None)?
        .expect("trigram candidates");
    assert_eq!(hits.len(), 2);
    assert!(hits.contains(&first));
    check(folder)?;
    append(&path, &speech(old, Uuid::new_v4(), 2, 2))?;
    append(
        &path,
        &json!({"lineID":first,"record":{"seq":3,"type":"correction","ref":1,"actor":"Mara"}}),
    )?;
    check(folder)
}

#[test]
fn directory_keeps_audio_identity_merge_membership_and_turns() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let sid = Uuid::new_v4();
    let origin = Uuid::new_v4();
    let audio = Uuid::new_v4();
    let path = archive::prepare_package(folder, sid)?.join("feed-journal.jsonl");
    let ids = [(); 6].map(|()| Uuid::new_v4());
    for (i, id) in ids.iter().enumerate() {
        let mut entry = speech(sid, *id, i + 1, 100 + i as i64);
        let line = &mut entry["line"];
        line["sessionStart"] = json!(88.5);
        match i {
            0 => {
                line["originLineID"] = json!(origin);
                line["audioSessionID"] = json!(audio);
                line["recordingOffset"] = json!(3.25);
            }
            1 => line["actor"] = json!("Mira"),
            2 => line["speaker"] = json!("Robin"),
            3 => {
                line["source"] = json!("Foundry");
                line["foundry"] = json!({"kind":"round"});
            }
            _ => {}
        }
        append(&path, &entry)?;
    }
    append(
        &path,
        &json!({"lineID":ids[0],"record":{"type":"correction","seq":7,"ref":1,"merged_refs":[6],"merged_duration_ms":4200}}),
    )?;
    let index = Index::open(folder)?;
    let rows = index.directory()?;
    assert_eq!(rows.iter().map(|row| row.id).collect::<Vec<_>>(), ids[..5]);
    assert_eq!(rows[0].session, sid);
    assert_eq!(rows[0].session_start, 88.5);
    assert_eq!(rows[0].time, 100.);
    assert_eq!(rows[0].audio_session_id, Some(audio));
    assert_eq!(rows[0].recording_offset, Some(3.25));
    assert_eq!(rows[0].duration_ms, Some(4200));
    assert_eq!(rows[0].origin_line_id, Some(origin));
    assert_eq!(rows[0].absorbed_ids, vec![ids[5]]);
    assert_ne!(rows[0].panel, rows[1].panel);
    assert_ne!(rows[0].panel, rows[2].panel);
    assert_eq!(rows[0].panel, rows[4].panel);
    assert!(!rows[0].foundry && rows[0].discord);
    assert!(rows[3].foundry && !rows[3].discord);
    assert_eq!(index.entries_by_id(&ids[..5])?, index.page(None, 0, 5)?);
    assert!(index.entries_by_id(&ids).is_err());
    let mut dialogue = Vec::new();
    index.visit_dialogue(|_, id, _| {
        dialogue.push(id);
        Ok(())
    })?;
    assert_eq!(dialogue, vec![ids[0], ids[1], ids[2], ids[4]]);
    Ok(())
}

#[test]
fn snapshot_is_read_only_and_keeps_revisions_with_their_rows() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let db = folder.join(DATABASE);
    assert!(Index::snapshot(folder).is_err());
    assert!(!db.exists());
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let id = Uuid::new_v4();
    let other = Uuid::new_v4();
    let path = archive::prepare_package(folder, a)?.join("feed-journal.jsonl");
    append(&path, &speech(a, id, 1, 0))?;
    archive::append_line(folder, b, &speech(b, other, 1, 1)["line"])?;
    let original = Index::open(folder)?.revisions()?;
    append(
        &path,
        &json!({"lineID":id,"record":{"type":"correction","ref":1,"seq":2,"actor":"Mira"}}),
    )?;
    {
        let snapshot = Index::snapshot(folder)?;
        assert!(snapshot.conn.execute("DELETE FROM sessions", []).is_err());
        assert_eq!(snapshot.revisions()?, original);
        assert!(snapshot.entries_by_id(&[id])?[0]["actor"].is_null());
        assert!(snapshot.entries_by_id(&[])?.is_empty());
    }
    {
        let index = Index::open_session(folder, a)?;
        assert_eq!(index.directory()?.len(), 1);
        assert!(index.entries_by_id(&[id, other]).is_err());
    }
    let snapshot = Index::snapshot(folder)?;
    assert_ne!(snapshot.revisions()?, original);
    assert_eq!(snapshot.entries_by_id(&[id])?[0]["actor"], "Mira");
    Ok(())
}

#[test]
fn upgrade_adds_paging_to_a_v1_cache_without_replaying() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let session = Uuid::new_v4();
    let id = Uuid::new_v4();
    archive::append_line(folder, session, &speech(session, id, 1, 7)["line"])?;
    let expected = Index::open(folder)?.directory()?;
    Connection::open(folder.join(DATABASE))?.execute_batch(
        "DROP INDEX timeline; DROP INDEX binned; DROP INDEX needs_legacy_replay;
         CREATE INDEX chronological ON entries(sort_time,session,position);
         CREATE TRIGGER forbid_replay BEFORE DELETE ON sessions
           BEGIN SELECT RAISE(ABORT,'unexpected replay'); END;
         PRAGMA user_version=1;",
    )?;
    assert!(Index::snapshot(folder).is_err());
    assert_eq!(Index::open(folder)?.directory()?, expected);
    assert_eq!(Index::snapshot(folder)?.directory()?, expected);
    Ok(())
}

#[test]
fn read_only_session_snapshot_requires_the_requested_source_revision() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path();
    let session = Uuid::new_v4();
    let other = Uuid::new_v4();
    let id = Uuid::new_v4();
    let package = archive::prepare_package(folder, session)?;
    let path = package.join("feed-journal.jsonl");
    append(&path, &speech(session, id, 1, 1))?;
    archive::append_line(folder, other, &speech(other, Uuid::new_v4(), 1, 2)["line"])?;
    let first = session_revision(folder, session)?;
    assert!(Index::session_snapshot(folder, session, &first).is_err());
    assert!(!folder.join(DATABASE).exists());
    drop(Index::open(folder)?);
    {
        let index = Index::session_snapshot(folder, session, &first)?;
        assert_eq!(index.sessions()?.len(), 1);
        assert_eq!(index.revisions()?, vec![(session, first.clone())]);
        assert!(index.page(Some(other), 0, 1).is_err());
    }
    archive::write_json(&package.join("binned-entries.json"), &json!([id]))?;
    let second = session_revision(folder, session)?;
    assert_ne!(first, second);
    assert!(Index::session_snapshot(folder, session, &second).is_err());
    drop(Index::open_session(folder, session)?);
    assert!(Index::session_snapshot(folder, session, &first).is_err());
    assert_eq!(
        Index::session_snapshot(folder, session, &second)?
            .binned_entries()?
            .len(),
        1
    );
    append(&path, &speech(session, Uuid::new_v4(), 2, 3))?;
    assert_ne!(second, session_revision(folder, session)?);
    archive::move_session(folder, session, true)?;
    assert!(session_revision(folder, session).is_err());
    Ok(())
}
