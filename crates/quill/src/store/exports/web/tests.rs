use super::*;

fn speech(session: Uuid, time: u64, text: &str) -> Value {
    json!({
        "id":Uuid::new_v4(), "session":session, "sessionStart":0, "time":time,
        "speaker":"Taylor", "source":"Discord", "text":text,
        "words":[{"text":text, "start_ms":1,"end_ms":82,"confidence":0.2,"alternatives":["port"]}]
    })
}

fn lines(bytes: &[u8]) -> StorageResult<Vec<Value>> {
    Ok(std::str::from_utf8(bytes)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?)
}

#[test]
fn sparse_confidence_matches_visible_sequence_across_index_and_replay() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let library = Library {
        folder: dir.path().to_owned(),
    };
    let session = Uuid::new_v4();
    let hidden = speech(session, 1, "private");
    let mut untimed = speech(session, 2, "untimed");
    untimed["words"] = json!([]);
    let mut corrected = speech(session, 3, "replaced");
    corrected["words"][0]["text"] = json!("discarded");
    let mut foundry = speech(session, 4, "roll");
    foundry["source"] = json!("Foundry");
    foundry["foundry"] = json!({"id":"internal", "kind":"roll", "user":"Taylor", "text":"roll"});
    for item in [
        speech(session, 0, "harbour"),
        hidden.clone(),
        untimed,
        corrected,
        foundry,
        speech(session, 5, "\"ship\""),
    ] {
        archive::append_line(dir.path(), session, &item)?;
    }
    library.set_bin(
        session,
        [serde_json::from_value(hidden["id"].clone())?],
        true,
    )?;
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    for indexed in [false, true] {
        if indexed {
            drop(Index::open_session(dir.path(), session)?);
        }
        let site =
            SnapshotCache::default().prepare(&library, session, false, SearchContext::default())?;
        assert!(!site.confidence.initialized());
        let rows = lines(&site.snapshot.feed)?;
        assert_eq!(rows.len(), 5);
        assert_eq!(serde_json::from_slice::<Value>(&site.metadata)?["count"], 5);
        assert!(rows.iter().all(|row| row.get("words").is_none()));
        assert_eq!(rows[3]["type"], "foundry");
        assert!(rows[3]["foundry"].get("id").is_none());
        let details = runtime.block_on(site.confidence()).expect("words");
        let sparse = lines(details)?;
        assert_eq!(sparse.len(), 2);
        assert_eq!(sparse[0]["seq"], 1);
        assert_eq!(sparse[1]["seq"], 5);
        assert_eq!(sparse[1]["words"][0]["text"], "\"ship\"");
        assert_eq!(sparse[0]["words"][0]["alternatives"][0], "port");
        assert!(details.ends_with(b"\n"));
        assert!(std::ptr::eq(
            details,
            runtime.block_on(site.confidence()).expect("same")
        ));
        assert_eq!(dir.path().join("campaign.sqlite3").exists(), indexed);
    }
    Ok(())
}

#[test]
fn reopen_rechecks_bin_metadata_external_edits_and_late_word_requests() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let library = Library {
        folder: dir.path().to_owned(),
    };
    let session = Uuid::new_v4();
    let first = speech(session, 1, "harbour");
    archive::append_line(dir.path(), session, &first)?;
    archive::append_line(dir.path(), session, &speech(session, 2, "ship"))?;
    let cache = SnapshotCache::default();
    drop(Index::open_session(dir.path(), session)?);
    let one = cache.prepare(&library, session, false, SearchContext::default())?;
    let two = cache.prepare(&library, session, false, SearchContext::default())?;
    assert!(Arc::ptr_eq(&one.snapshot, &two.snapshot));
    let package = library.package(session)?;
    write(&package.join("binned-entries.json"), &json!([first["id"]]))?;
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    assert_eq!(runtime.block_on(one.confidence()), Err("409 Conflict"));
    let third = cache.prepare(&library, session, false, SearchContext::default())?;
    assert_eq!(third.snapshot.count, 1);
    assert_eq!(lines(&third.snapshot.feed)?[0]["text"], "ship");
    assert_eq!(two.snapshot.count, 2);
    archive::rename_session(dir.path(), session, "At sea")?;
    let fourth = cache.prepare(&library, session, false, SearchContext::default())?;
    assert_eq!(
        serde_json::from_slice::<Value>(&fourth.metadata)?["title"],
        "At sea"
    );
    archive::append_line(dir.path(), session, &speech(session, 3, "dock"))?;
    let fifth = cache.prepare(&library, session, false, SearchContext::default())?;
    assert_eq!(lines(&fifth.snapshot.feed)?[1]["text"], "dock");
    archive::move_session(dir.path(), session, true)?;
    assert!(
        cache
            .prepare(&library, session, false, SearchContext::default())
            .is_err()
    );
    Ok(())
}

#[test]
fn audio_options_and_external_recording_changes_are_checked_on_reopen() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let library = Library {
        folder: dir.path().to_owned(),
    };
    let session = Uuid::new_v4();
    let source = Uuid::new_v4();
    let mut line = speech(session, 10, "ship");
    line["audioSessionID"] = json!(source);
    archive::append_line(dir.path(), session, &line)?;
    let package = library.package(source)?;
    let start = package.join("recording-start.json");
    write(&start, &8.)?;
    let mut recorder =
        quill_core::recording::Recorder::start(package.join("recording.wav"), 0., true)?;
    recorder.ingest(&[0.25; 16000], true, 0.);
    assert!(recorder.finish()?);
    let cache = SnapshotCache::default();
    let with = cache.prepare(&library, session, true, SearchContext::default())?;
    assert_eq!(with.audio.len(), 1);
    assert_eq!(lines(&with.snapshot.feed)?[0]["recording_offset_ms"], 2000);
    write(&start, &7.)?;
    let updated = cache.prepare(&library, session, true, SearchContext::default())?;
    assert_eq!(
        lines(&updated.snapshot.feed)?[0]["recording_offset_ms"],
        3000
    );
    let without = cache.prepare(&library, session, false, SearchContext::default())?;
    assert!(without.audio.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&without.metadata)?["audio"],
        json!([])
    );
    assert_eq!(
        lines(&without.snapshot.feed)?[0]["recording_offset_ms"],
        10000
    );
    drop(cache.prepare(&library, session, true, SearchContext::default())?);
    fs::remove_file(start)?;
    assert!(
        cache
            .prepare(&library, session, true, SearchContext::default())
            .is_err()
    );
    Ok(())
}

#[test]
fn lazy_find_metadata_follows_only_visible_rows_and_one_share() -> StorageResult<()> {
    use quill_core::{references, review};
    let dir = tempfile::tempdir()?;
    let library = Library {
        folder: dir.path().to_owned(),
    };
    let session = Uuid::new_v4();
    let mut first = speech(session, 1, "Trade routes");
    first["source"] = json!("Microphone");
    first["actor"] = json!("Pilot");
    let mut hidden = speech(session, 2, "Private words");
    hidden["speaker"] = json!("Hidden");
    let third = speech(session, 3, "Finish");
    for row in [&first, &hidden, &third] {
        archive::append_line(dir.path(), session, row)?;
    }
    library.set_bin(
        session,
        [serde_json::from_value(hidden["id"].clone())?],
        true,
    )?;
    let package = library.package(session)?;
    write(
        &package.join("chapters.json"),
        &json!({"markers":[
            {"id":Uuid::new_v4(),"lineID":first["id"],"title":"Watch","kind":"scene"},
            {"id":Uuid::new_v4(),"lineID":hidden["id"],"title":"Hidden","kind":"chapter"},
            {"id":Uuid::new_v4(),"lineID":third["id"],"title":"Crossing","kind":"chapter"}
        ]}),
    )?;
    write(
        &package.join("highlights.json"),
        &json!([
            {"id":Uuid::new_v4(),"lineID":first["id"],"location":0,"length":5,"colour":2,"note":"Confidential"},
            {"id":Uuid::new_v4(),"lineID":first["id"],"location":1,"length":3,"colour":7,"localOnly":true}
        ]),
    )?;
    review::mark(
        dir.path(),
        &serde_json::from_value::<Line>(first.clone())?.review_entry(),
    )?;
    let reference = dir.path().join("Guide.md");
    fs::write(
        &reference,
        "# Trade Routes\nConfidential body of the section.\n",
    )?;
    let doc = references::Document::import(&reference, None)?;
    references::Library::save(dir.path(), std::slice::from_ref(&doc))?;
    let context = SearchContext {
        gm: Some("Taylor".into()),
        speakers: vec!["Taylor".into(), "Hidden".into()],
        actors: vec!["Pilot".into(), "Hidden".into()],
        roster: vec!["Pilot".into()],
        reference_ids: [doc.id].into_iter().collect(),
        ..SearchContext::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let cache = SnapshotCache::default();
    let site = cache.prepare(&library, session, false, context)?;
    let rows = lines(&site.snapshot.feed)?;
    assert_eq!(rows[0]["source"], "microphone");
    assert_eq!(rows[1]["source"], "speaker");
    assert_eq!(rows[0]["confidence"], 0.2);
    assert!(rows[0]["day"].is_string());
    let bytes = runtime.block_on(site.search_data(false)).expect("search");
    assert!(!site.flags.initialized() && !site.confidence.initialized());
    assert!(std::ptr::eq(
        bytes,
        runtime.block_on(site.search_data(false)).expect("same")
    ));
    let info: Value = serde_json::from_slice(bytes)?;
    for private in [
        "private",
        "confidential",
        "hidden",
        &session.to_string(),
        &first["id"].to_string(),
    ] {
        assert!(!info.to_string().to_lowercase().contains(private));
    }
    assert_eq!(info["lists"]["gm"], json!(["taylor"]));
    assert_eq!(info["lists"]["actors"], json!(["pilot"]));
    assert_eq!(info["rows"][0]["colours"], json!([2]));
    assert_eq!(info["rows"][0]["reviewed"], true);
    assert_eq!(info["rows"][0]["references"][0][0], "Guide");
    assert_eq!(info["rows"][0]["scene"], "watch");
    assert_eq!(info["rows"][1]["chapter"], "crossing");
    assert!(info["rows"][1].get("scene").is_none());
    let flags: Vec<bool> =
        serde_json::from_slice(runtime.block_on(site.search_data(true)).expect("flags"))?;
    assert_eq!(flags, [false, true]);
    let fresh = cache.prepare(&library, session, false, SearchContext::default())?;
    assert!(!fresh.annotations.initialized());
    library.set_bin(
        session,
        [serde_json::from_value(first["id"].clone())?],
        true,
    )?;
    assert_eq!(
        runtime.block_on(fresh.search_data(false)),
        Err("409 Conflict")
    );
    assert_eq!(
        runtime.block_on(fresh.search_data(true)),
        Err("409 Conflict")
    );
    Ok(())
}
