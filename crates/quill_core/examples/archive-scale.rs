//! Run via scripts/benchmark-archive.py against a disposable synthetic campaign.
#![allow(
    unused_crate_dependencies,
    reason = "The archive benchmark inherits dependencies used by the rest of quill_core"
)]
use quill_core::{archive, campaigns::Campaign, storage::Index, transfer, StorageResult};
use std::{env, path::Path, time::Instant};
use uuid::Uuid;

fn main() -> StorageResult<()> {
    let args: Vec<_> = env::args().collect();
    let folder = Path::new(&args[1]);
    assert!(folder.join("synthetic-fixture").exists());
    let n: usize = args[2].parse()?;
    let mode = args[3].as_str();
    if matches!(mode, "export" | "restore") {
        return portable_copy(folder, n, mode);
    }
    if let Some(session) = mode.strip_prefix("refresh-") {
        let session = Uuid::parse_str(session)?;
        let start = Instant::now();
        let index = Index::open_session(folder, session)?;
        let mut count = 0;
        index.visit_pages(None, 512, |rows| {
            count += rows.len();
            Ok(())
        })?;
        assert_eq!(count, n);
        println!("{:.3}", start.elapsed().as_secs_f64() * 1000.);
        return Ok(());
    }
    let session = Uuid::from_u128(10_000_000 + (n / 1000 - 1) as u128);
    let last = Uuid::from_u128(1_000_000 + n as u128 - 1);
    for trial in 0..if mode == "cold" { 1 } else { 3 } {
        // Vary the last journal only, after all baseline measurements.
        if mode == "edit" {
            let patch = serde_json::json!({"lineID":last,"record":{
                "type":"correction","ref":1000,"seq":1101+trial,"text":format!("Signal lantern {trial}")}});
            archive::append(
                &archive::package(folder, session).join("feed-journal.jsonl"),
                format!("{patch}\n").as_bytes(),
                true,
            )?;
        }
        let start = Instant::now();
        let rows = match mode {
            "raw" => archive::load(folder)?,
            "cold" | "page" => Index::open(folder)?.page(None, 0, 100)?,
            "full" => Index::open(folder)?.load(None)?,
            "edit" => {
                let index = Index::open_session(folder, session)?;
                let rows = index.page(None, 999, 1)?;
                assert_eq!(rows[0]["text"], format!("Signal lantern {trial}"));
                println!("{:.3}", start.elapsed().as_secs_f64() * 1000.);
                continue;
            }
            "search" => {
                let query = quill_core::search::Query::parse("lantern").expect("query");
                let ids = Index::open(folder)?
                    .candidates(&query, None, None)?
                    .expect("FTS query");
                assert_eq!(ids, std::collections::HashSet::from([last]));
                println!("{:.3}", start.elapsed().as_secs_f64() * 1000.);
                continue;
            }
            "stream" => {
                let index = Index::open(folder)?;
                let mut count = 0;
                index.visit_pages(None, 512, |rows| {
                    assert_eq!(rows[0]["actor"], "Mara");
                    count += rows.len();
                    Ok(())
                })?;
                assert_eq!(count, n);
                println!("{:.3}", start.elapsed().as_secs_f64() * 1000.);
                continue;
            }
            _ => panic!("unknown benchmark"),
        };
        let elapsed = start.elapsed();
        assert_eq!(
            rows.len(),
            if matches!(mode, "page" | "cold") {
                100
            } else {
                n
            }
        );
        assert_eq!(rows[0]["actor"], "Mara");
        println!("{:.3}", elapsed.as_secs_f64() * 1000.);
    }
    Ok(())
}

fn portable_copy(folder: &Path, lines: usize, mode: &str) -> StorageResult<()> {
    let sessions = lines / 1000;
    assert_eq!(sessions * 1000, lines);
    let destination = folder.join("synthetic.zip");
    if mode == "export" {
        assert!(!destination.exists());
        let campaign = Campaign {
            id: Uuid::from_u128(42),
            name: "Lantern Coast".into(),
            server_name: "Lighthouse".into(),
            channel_members: vec!["Alex".into()],
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        let notes = (0..sessions)
            .map(|session| transfer::Note {
                id: Uuid::from_u128(10_000_000 + session as u128),
                markdown: "**Alex · Mara** We should return to the lighthouse.\n".repeat(1000),
            })
            .collect();
        let start = Instant::now();
        transfer::export(transfer::Export {
            destination,
            folder: folder.to_owned(),
            campaign,
            notes,
        })?;
        println!("{:.3}", start.elapsed().as_secs_f64() * 1000.);
    } else {
        let temp = tempfile::tempdir()?;
        let start = Instant::now();
        let result = transfer::import(temp.path(), &destination)?;
        let elapsed = start.elapsed();
        assert!(!result.legacy);
        assert_eq!(result.sessions, sessions);
        let campaign = temp.path().join(result.campaign.name).join(".callnotes");
        for session in 0..sessions {
            let id = Uuid::from_u128(10_000_000 + session as u128);
            let restored = archive::package(&campaign, id).join("feed-journal.jsonl");
            assert_eq!(std::fs::read_to_string(restored)?.lines().count(), 1100);
        }
        println!("{:.3}", elapsed.as_secs_f64() * 1000.);
    }
    Ok(())
}
