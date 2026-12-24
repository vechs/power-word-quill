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
