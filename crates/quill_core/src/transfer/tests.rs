use super::*;
use zip::{write::SimpleFileOptions, ZipWriter};

fn fixture(path: &Path, files: &[(&str, &str)]) -> StorageResult<()> {
    let mut zip = ZipWriter::new(File::create(path)?);
    for &(name, body) in files {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(body.as_bytes())?;
    }
    zip.finish()?;
    Ok(())
}

#[test]
fn recording_import_checks_total_space_and_stops_if_capacity_falls() -> StorageResult<()> {
    use std::cell::Cell;

    let dir = tempfile::tempdir()?;
    let root = dir.path().join("target");
    let original = campaigns::create(&root, "Local", "Server")?;
    let path = dir.path().join("old.zip");
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    fixture(
        &path,
        &[
            (&format!("{first}/Transcript.jsonl"), ""),
            (&format!("{first}/recording.wav"), "audio"),
            (&format!("{second}/Transcript.jsonl"), ""),
            (&format!("{second}/recording.wav"), "audio"),
        ],
    )?;
    let read_root = || -> io::Result<BTreeSet<_>> {
        fs::read_dir(&root)?
            .map(|item| item.map(|entry| entry.file_name()))
            .collect()
    };
    let before = read_root()?;

    for (free, checks) in [(IMPORT_RESERVE + 9, 1), (IMPORT_RESERVE + 10, 3)] {
        let calls = Cell::new(0);
        let result = import_with_space(&root, &path, |stage| {
            assert_eq!(stage.parent(), Some(root.as_path()));
            let call = calls.get();
            calls.set(call + 1);
            // Leave room for the first recording, then simulate another writer
            // consuming space before the second recording can be written.
            Ok(if call < 2 { free } else { IMPORT_RESERVE })
        });
        let error = result.expect_err("ZIP import must stop before using the reserve");
        assert!(error.to_string().contains("Not enough free space"));
        assert_eq!(calls.get(), checks);
        assert_eq!(read_root()?, before);
        assert_eq!(campaigns::load(&root)?, std::slice::from_ref(&original));
    }
    Ok(())
}

#[test]
fn both_legacy_layouts_recover_nested_corrections_and_recordings() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("old.zip");
    let mac = Uuid::new_v4().to_string().to_uppercase();
    let linux = Uuid::new_v4();
    let source = Uuid::new_v4();
    let records = format!(
        concat!(
            "{{\"type\":\"speech\",\"seq\":1,\"start_ms\":100,\"end_ms\":600,\"text\":\"First\",\"speaker\":\"You\",\"audio_session_id\":\"{}\",\"recording_offset_ms\":150}}\n",
            "{{\"type\":\"correction\",\"seq\":2,\"manual\":1,\"after_type\":\"seq\",\"after\":1,\"speaker\":\"A\",\"text\":\"Second\"}}\n",
            "{{\"type\":\"correction\",\"seq\":3,\"manual\":2,\"after_type\":\"manual\",\"after\":1,\"speaker\":\"B\",\"text\":\"\"}}\n",
            "{{\"type\":\"correction\",\"seq\":4,\"ref\":3,\"text\":\"Third\",\"actor\":\"Mira\"}}\n"
        ),
        source
    );
    fixture(
        &path,
        &[
            (&format!("{mac}/{mac}.jsonl"), &records),
            (&format!("{mac}/{source}.aiff"), "shared"),
            (
                &format!("{linux}/Transcript.jsonl"),
                "{\"type\":\"speech\",\"seq\":1,\"start_ms\":1000,\"end_ms\":1500,\"text\":\"Hello\",\"speaker\":\"Player\"}\n",
            ),
            (&format!("{linux}/Recording.mp3"), "audio"),
        ],
    )?;
    let result = import(dir.path(), &path)?;
    assert!(result.legacy);
    assert!(result.campaign.server_name.is_empty());
    assert_eq!(result.sessions, 2);
    let root = dir.path().join(result.campaign.name);
    let folder = root.join(".callnotes");
    assert_eq!(
        fs::read_to_string(root.join(format!("{mac}.jsonl")))?,
        records
    );
    let lines = archive::load(&folder)?;
    assert_eq!(
        lines
            .iter()
            .map(|l| l["text"].as_str().expect("JSON string"))
            .collect::<Vec<_>>(),
        ["First", "Second", "Third", "Hello"]
    );
    assert_eq!(lines[0]["source"], "Microphone");
    assert_eq!(lines[0]["recordingOffset"], 0.15);
    assert_eq!(lines[2]["actor"], "Mira");
    assert_eq!(
        fs::read(archive::package(&folder.join("SharedAudio"), source).join("recording.aiff"))?,
        b"shared"
    );
    assert_eq!(
        fs::read(archive::package(&folder, linux).join("recording.mp3"))?,
        b"audio"
    );
    Ok(())
}

#[test]
fn bad_archives_leave_no_campaign_or_partial_files() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bad.zip");
    let root = dir.path().join("target");
    let original = campaigns::create(&root, "Local", "Server")?;
    let a = format!("{}/Transcript.jsonl", Uuid::from_u128(1));
    let b = format!("{}/Transcript.jsonl", Uuid::from_u128(2));
    let valid = "{\"type\":\"speech\",\"seq\":1,\"start_ms\":0,\"end_ms\":10,\"speaker\":\"A\",\"text\":\"Hi\"}\n";
    for (name, body) in [
        ("../outside", "unexpected"),
        (INDEX, "{}"),
        (&b, "{\"seq\":2,\"type\":\"correction\",\"ref\":1}\n"),
        (&b, "unfinished"),
        (&a.to_lowercase(), valid),
    ] {
        fixture(&path, &[(&a, valid), (name, body)])?;
        assert!(import(&root, &path).is_err());
        assert_eq!(campaigns::load(&root)?, std::slice::from_ref(&original));
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        assert!(!dir.path().join("outside").exists());
    }
    Ok(())
}

#[test]
fn replay_and_zip_require_an_acyclic_final_merge_forest() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("session.zip");
    let root = dir.path().join("import");
    let id = Uuid::new_v4();
    let name = format!("{id}/Transcript.jsonl");
    let mut records = vec![
        json!({"seq":1,"type":"speech","start_ms":0,"end_ms":10,"speaker":"A","text":"One"}),
        json!({"seq":2,"type":"speech","start_ms":10,"end_ms":20,"speaker":"A","text":"Two"}),
        json!({"seq":3,"type":"speech","start_ms":20,"end_ms":30,"speaker":"A","text":"Three"}),
        json!({"seq":4,"type":"correction","ref":1,"merged_refs":[3],"merged_duration_ms":30}),
    ];
    let mut index = legacy_index(std::slice::from_ref(&name), 50.)?;
    index.version = VERSION;
    for (parent, child, failure) in [
        (2, 3, Some("more than one active merge")),
        (3, 1, Some("cycle")),
        (2, 3, None),
    ] {
        records.truncate(4);
        records.push(json!({"seq":5,"type":"correction","ref":parent,"merged_refs":[child],"merged_duration_ms":20}));
        if failure.is_none() {
            // Even a transient conflict is valid when later edits release it.
            records.push(json!({"seq":6,"type":"correction","ref":1,"merged_refs":[]}));
            records.push(json!({"seq":7,"type":"correction","ref":1,"merged_refs":[2],"merged_duration_ms":30}));
        }
        let raw: Vec<_> = records.iter().map(Value::to_string).collect();
        let bytes = campaigns::recover_records(id, 50., raw.clone())?;
        let events = serde_json::Deserializer::from_slice(&bytes)
            .into_iter::<Event>()
            .collect::<Result<Vec<_>, _>>()?;
        let expected = json!([events[1].line_id, events[2].line_id]);
        index.sessions.insert(
            id,
            to_raw_value(&Session {
                feed: name.clone(),
                events,
                ..Default::default()
            })?,
        );
        fixture(
            &path,
            &[
                (&name, &format!("{}\n", raw.join("\n"))),
                (INDEX, &serde_json::to_string(&index)?),
            ],
        )?;

        let replay_folder = dir.path().join("replay");
        let package = archive::prepare_package(&replay_folder, id)?;
        fs::write(package.join("feed-journal.jsonl"), bytes)?;
        let replay = archive::load_scope(&replay_folder, Some(id));
        let imported = import(&root, &path);
        if let Some(reason) = failure {
            for error in [
                replay.expect_err("invalid replay"),
                imported.expect_err("invalid ZIP"),
            ] {
                assert!(error.to_string().contains(reason), "{error}");
            }
            assert_eq!(fs::read_dir(&root)?.count(), 0);
        } else {
            let imported = imported?;
            for rows in [
                replay?,
                archive::load(&root.join(imported.campaign.name).join(".callnotes"))?,
            ] {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0]["absorbedIDs"], expected);
            }
        }
    }
    Ok(())
}

#[test]
fn transfer_only_publishes_complete_events_and_preserves_exclusions() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let campaign = campaigns::create(dir.path(), "Table", "Table")?;
    let folder = dir.path().join("Table/.callnotes");
    let id = Uuid::new_v4();
    let package = archive::prepare_package(&folder, id)?;
    let feed = "{\"seq\":1,\"type\":\"speech\",\"start_ms\":0,\"end_ms\":200,\"speaker\":\"A\",\"text\":\"One\"}\n";
    let records = campaigns::recover_records(id, 50., vec![feed.into()])?;
    let event: Event = serde_json::from_slice(&records)?;
    fs::write(package.join("feed-journal.jsonl"), records)?;
    store(&package, "removed-entries.json", &vec![event.line_id])?;
    let filename = format!("{}.jsonl", id.to_string().to_uppercase());
    fs::write(
        folder
            .parent()
            .expect("campaign parent folder")
            .join(&filename),
        format!("{feed}{{"),
    )?;
    let line = json!({"session":id,"id":Uuid::new_v4(),"speaker":"B","text":"Legacy","time":51.5,"sessionStart":50.,"source":"Discord"});
    archive::append_line(&folder, id, &line)?;
    crate::chapters::request(
        json!({"folder":folder,"session":id,"action":"save","kind":"scene","title":"Arrival","lineID":line["id"]}),
    )?;
    let path = dir.path().join("test.zip");
    export(Export {
        destination: path.clone(),
        campaign,
        folder,
        notes: vec![Note {
            id,
            markdown: "Legacy".into(),
        }],
    })?;
    let result = import(dir.path(), &path)?;
    let target = dir.path().join(result.campaign.name);
    let imported = archive::load(&target.join(".callnotes"))?;
    let notes = crate::chapters::request(
        json!({"folder":target.join(".callnotes"),"session":id,"action":"load"}),
    )?;
    assert_eq!(notes["markers"][0]["title"], "Arrival");
    assert_eq!(notes["markers"][0]["lineID"], line["id"]);
    assert!(notes.get("report").is_none());
    assert_eq!(imported, [line]);
    let records = fs::read_to_string(target.join(filename))?;
    assert!(records.starts_with(feed));
    assert_eq!(records.lines().count(), 2);
    assert_eq!(
        serde_json::from_str::<Value>(records.lines().last().expect("valid JSON fixture"))?["seq"],
        2
    );
    Ok(())
}

#[test]
fn event_feed_roundtrip_rejects_hidden_fields_and_event_edits() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let id = Uuid::new_v4();
    let stream = dir.path().join("test.zip");
    let event = json!({"id":"tableRoll","kind":"hero_point","user":"Player","text":"Reroll with Hero Point · 17","total":17});
    let mut record =
        json!({"seq":1,"type":"foundry","start_ms":3200,"recording_offset_ms":700,"foundry":event});
    let file = format!("{id}/Transcript.jsonl");
    for extra in [
        json!({"blind":true}),
        json!({"formula":"secret"}),
        json!({"text":"<span hidden>secret</span>"}),
    ] {
        let mut invalid = record.clone();
        invalid["foundry"]
            .as_object_mut()
            .expect("JSON object")
            .extend(extra.as_object().expect("JSON object").clone());
        fixture(&stream, &[(&file, &format!("{invalid}\n"))])?;
        assert!(import(dir.path(), &stream).is_err());
    }
    let edit = json!({"seq":2,"type":"correction","ref":1,"text":"altered"});
    fixture(&stream, &[(&file, &format!("{record}\n{edit}\n"))])?;
    assert!(import(dir.path(), &stream).is_err());
    let manual = json!({"seq":2,"type":"correction","manual":1,"after_type":"seq","after":1,"speaker":"Player","text":"After"});
    record["foundry"]["token"] = json!("Cast");
    fixture(&stream, &[(&file, &format!("{record}\n{manual}\n"))])?;
    let out = import(dir.path(), &stream)?;
    let folder = dir.path().join(out.campaign.name).join(".callnotes");
    let items = archive::load(&folder)?;
    assert_eq!(items[0]["source"], "Foundry");
    assert_eq!(items[0]["recordingOffset"], 0.7);
    assert_eq!(items[0]["actor"], "Cast");
    assert_eq!(items[1]["text"], "After");
    Ok(())
}

#[test]
fn generated_mix_only_lives_in_zip_and_sources_survive_roundtrip() -> StorageResult<()> {
    use crate::recording::{open_tracks, solo_bytes, track_paths, Recorder};
    for (solo, independent) in [(false, false), (true, false), (false, true)] {
        let root = tempfile::tempdir()?;
        let id = Uuid::new_v4();
        let campaign = campaigns::create(root.path(), "Test", "Local")?;
        let folder = root.path().join(&campaign.name).join(".callnotes");
        let package = archive::prepare_package(&folder, id)?;
        store(&package, "recording-start.json", &100.)?;
        store(&package, "recording-format.json", &"wav")?;
        let path = package.join("recording.wav");
        fs::write(package.join("recording.spatial"), b"private overlap")?;
        fs::write(folder.join("room-layout.json"), b"private layout")?;
        let mut recorder = Recorder::start(path.clone(), 0., solo)?;
        recorder.ingest(&[0.5; 1600], true, 0.);
        if independent {
            for speaker in ["River", "Sky"] {
                recorder.ingest_speaker(Uuid::new_v4(), speaker, &[-0.125; 1600], 0.)?;
            }
        } else if !solo {
            recorder.ingest(&[-0.25; 1600], false, 0.);
        }
        assert!(recorder.finish()?);
        assert_eq!(
            package.join("recording.speakers.json").exists(),
            independent
        );
        let zip = root.path().join("out.zip");
        export(Export {
            destination: zip.clone(),
            folder,
            campaign,
            notes: vec![Note {
                id,
                markdown: String::new(),
            }],
        })?;
        let prefix = id.to_string().to_uppercase();
        assert!(!path.exists());
        let mut files = ZipArchive::new(File::open(&zip)?)?;
        assert!(!files
            .file_names()
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|n| n.contains("recording.spatial")
                || n.contains("recording.speaker")
                || n.contains("room-layout")));
        let mut bytes = Vec::new();
        files
            .by_name(&format!("{prefix}/recording.wav"))?
            .read_to_end(&mut bytes)?;
        assert_eq!(
            &bytes[44..],
            (if solo { 16384i16 } else { 5734i16 })
                .to_le_bytes()
                .repeat(1600)
        );
        assert!(files
            .by_name(&format!("{prefix}/recording.microphone.wav"))
            .is_ok());
        assert_eq!(
            files
                .by_name(&format!("{prefix}/recording.discord.wav"))
                .is_ok(),
            !solo
        );
        let imported = import(root.path(), &zip)?;
        let restored = archive::package(
            &root.path().join(imported.campaign.name).join(".callnotes"),
            id,
        )
        .join("recording.wav");
        assert!(!restored.exists());
        for (original, copy) in track_paths(&path)
            .into_iter()
            .zip(track_paths(&restored))
            .take(if solo { 1 } else { 2 })
        {
            assert_eq!(fs::read(original)?, fs::read(copy)?);
        }
        assert_eq!(solo_bytes(&restored)?, solo.then_some(3200));
        assert_eq!(open_tracks(&restored)?.is_some(), !solo);
    }
    Ok(())
}

#[test]
fn packed_sessions_remain_v1_objects_and_validate_before_install() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let campaign = campaigns::create(dir.path(), "Table", "Table")?;
    let folder = dir.path().join("Table/.callnotes");
    let destination = dir.path().join("multi.zip");
    let first = Uuid::from_u128(1);
    let last = Uuid::from_u128(2);
    let make_request = |ids: &[Uuid]| Export {
        folder: folder.clone(),
        campaign: campaign.clone(),
        destination: destination.clone(),
        notes: ids
            .iter()
            .map(|&id| Note {
                id,
                markdown: "Hello".into(),
            })
            .collect(),
    };
    let feed = "{\"seq\":1,\"type\":\"speech\",\"start_ms\":0,\"end_ms\":200,\"speaker\":\"A\",\"text\":\"Hello\"}\n";
    for id in [first, last] {
        let package = archive::prepare_package(&folder, id)?;
        let events = campaigns::recover_records(id, 50., vec![feed.into()])?;
        fs::write(package.join("feed-journal.jsonl"), events)?;
    }
    export(make_request(&[first, last]))?;
    let saved = fs::read(&destination)?;
    assert!(export(make_request(&[first, first])).is_err());
    assert!(fs::read(&destination)? == saved);
    let mut zip = ZipArchive::new(File::open(&destination)?)?;
    let mut index: Value = serde_json::from_str(&text(&mut zip, INDEX)?)?;
    assert_eq!(index["version"], 1);
    for id in [first, last] {
        let data = &index["sessions"][id.to_string()];
        assert!(data["events"][0]["lineID"].is_string());
        assert!(data["feed"].is_string());
    }
    let restored = import(dir.path(), &destination)?;
    assert_eq!(restored.sessions, 2);

    // A late decode error must discard the entire stage, including session one.
    let first_feed = index["sessions"][first.to_string()]["feed"]
        .as_str()
        .expect("feed")
        .to_owned();
    index["sessions"][last.to_string()]["events"] = json!("invalid");
    let malformed = dir.path().join("malformed.zip");
    fixture(
        &malformed,
        &[(INDEX, &index.to_string()), (&first_feed, feed)],
    )?;
    let fresh = tempfile::tempdir()?;
    assert!(import(fresh.path(), &malformed).is_err());
    assert!(fs::read_dir(fresh.path())?.next().is_none());
    Ok(())
}

fn indexed_fixture(path: &Path, campaign: Uuid, session: Uuid, line: Uuid) -> StorageResult<()> {
    let feed = format!("{session}/transcript.jsonl");
    let index = json!({
        "version":1,"campaign":{"name":"Synthetic coast","id":campaign},
        "actors":[],"cast":Cast::default(),"references":[],"reviewed":{},"recordings":{},
        "sessions":{session.to_string():{"feed":feed,"highlights":[],"binned":[],"removed":[],
            "events":[{"lineID":line,"publishAt":51.0,"line":{"id":line,"session":session,
                "speaker":"A","text":"Harbour","source":"Discord","time":51.0,"sessionStart":50.0}}]}}
    });
    let speech = "{\"type\":\"speech\",\"seq\":1,\"speaker\":\"A\",\"text\":\"Harbour\",\"start_ms\":1000,\"end_ms\":1200}\n";
    fixture(
        path,
        &[
            (INDEX, &index.to_string()),
            (&feed, speech),
            ("transcript.md", "Harbour"),
        ],
    )
}

#[test]
fn bulk_check_and_install_preserve_indexed_ids_without_overwriting_names() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("new");
    let paths = ["a.zip", "b.zip", "c.zip"].map(|name| tmp.path().join(name));
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    let sessions = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let lines = [Uuid::new_v4(), Uuid::new_v4()];
    for i in 0..2 {
        indexed_fixture(&paths[i], ids[i], sessions[i], lines[i])?;
    }
    fixture(
        &paths[2],
        &[
            (&format!("{}/transcript.jsonl", sessions[2]), ""),
            (&format!("{}/recording.wav", sessions[2]), "audio"),
        ],
    )?;
    let checked = migrate_zips(&root, &paths, MigrationMode::Check)?;
    assert_eq!(
        (checked.campaigns, checked.sessions, checked.legacy),
        (3, 3, 1)
    );
    assert!(checked.expanded_bytes > 5);
    assert!(!root.exists());
    assert_eq!(fs::read_dir(tmp.path())?.count(), 3);
    assert_eq!(
        migrate_zips(&root, &paths, MigrationMode::Install)?,
        checked
    );
    let installed = campaigns::load(&root)?;
    assert_eq!(installed.len(), 3);
    for i in 0..2 {
        let item = installed
            .iter()
            .find(|c| c.id == ids[i])
            .expect("original identity");
        assert!(item.server_name.is_empty());
        assert_eq!(item.name, ["Synthetic coast", "Synthetic coast (2)"][i]);
        let rows = archive::load(&root.join(&item.name).join(".callnotes"))?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["session"], sessions[i].to_string());
        assert_eq!(rows[0]["id"], lines[i].to_string());
    }
    let source = fs::read(&paths[0])?;
    assert!(migrate_zips(&root, &paths, MigrationMode::Install).is_err());
    assert_eq!(fs::read(&paths[0])?, source);
    assert_eq!(campaigns::load(&root)?, installed);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&root)?.permissions().mode() & 0o077, 0);
    }
    Ok(())
}

#[test]
fn bulk_rolls_back_on_late_collision_or_invalid_member() -> StorageResult<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("new");
    let paths = ["first.zip", "second.zip"].map(|name| tmp.path().join(name));
    let (campaign, session) = (Uuid::new_v4(), Uuid::new_v4());
    indexed_fixture(&paths[0], campaign, session, Uuid::new_v4())?;
    let rejected = || -> StorageResult<()> {
        for mode in [MigrationMode::Check, MigrationMode::Install] {
            let error = migrate_zips(&root, &paths, mode).expect_err("invalid second file");
            assert!(error.to_string().starts_with("Archive 2 failed."));
            assert!(!error.to_string().contains("Harbour"));
            assert!(!root.exists());
            assert_eq!(fs::read_dir(tmp.path())?.count(), 2);
        }
        Ok(())
    };
    indexed_fixture(&paths[1], campaign, Uuid::new_v4(), Uuid::new_v4())?;
    rejected()?;
    indexed_fixture(&paths[1], Uuid::new_v4(), session, Uuid::new_v4())?;
    rejected()?;
    fixture(&paths[1], &[("../escape", "Harbour")])?;
    rejected()?;
    assert!(migrate_zips(&root, &[], MigrationMode::Install).is_err());
    assert!(migrate_zips(&root, &vec![paths[0].clone(); 65], MigrationMode::Install).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        fs::remove_file(&paths[1])?;
        symlink(&paths[0], &paths[1])?;
        rejected()?;
        symlink("missing", &root)?;
        assert!(migrate_zips(&root, &paths[..1], MigrationMode::Install).is_err());
        assert!(root.is_symlink());
    }
    Ok(())
}

#[test]
fn transfer_index_rejects_duplicate_uuid_spellings() {
    let id = Uuid::from_u128(0xabc);
    let encoded = format!(
        r#"{{"{id}":{{}},"{}":{{}}}}"#,
        id.to_string().to_uppercase()
    );
    let mut input = serde_json::Deserializer::from_str(&encoded);
    assert!(unique_records::<_, Box<RawValue>>(&mut input).is_err());
}
