//! Run via scripts/benchmark-archive.py against a disposable synthetic campaign.
use quill_core::{archive, storage::Index, StorageResult};
use std::{env, path::Path, time::Instant};
use uuid::Uuid;

fn main() -> StorageResult<()> {
    let args: Vec<_> = env::args().collect();
    let folder = Path::new(&args[1]);
    assert!(folder.join("synthetic-fixture").exists());
    let n: usize = args[2].parse()?;
    let mode = args[3].as_str();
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
