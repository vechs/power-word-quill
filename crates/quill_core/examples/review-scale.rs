//! Compare Review Queue scans on synthetic campaigns without touching player archives.
#![allow(
    unused_crate_dependencies,
    reason = "The review benchmark inherits dependencies used by the rest of quill_core"
)]
use quill_core::{
    references::{Document, Library},
    review::{scan, Entry},
    StorageResult,
};
use std::{fmt::Write, time::Instant};
use uuid::Uuid;

fn main() -> StorageResult<()> {
    let folder = tempfile::tempdir()?;
    let mut documents = Vec::new();
    for book in 0..100 {
        let path = folder.path().join(format!("Gazetteer{book}.md"));
        let mut body = String::from("# Silvershore\n");
        for landmark in 0..100 {
            writeln!(body, "Settlement{book:04}{landmark:02}")?;
        }
        std::fs::write(&path, body)?;
        documents.push(Document::import(&path, None)?);
    }
    let references = Library::new(documents);
    for (label, spacing) in [("normal", 4.), ("dense", 0.25)] {
        let entries: Vec<_> = (0..6000_u32)
            .map(|i| Entry {
                id: Uuid::from_u128(u128::from(i + 1)),
                session: Uuid::from_u128(u128::from(i / 1500 + 1)),
                time: f64::from(i) * spacing,
                speaker: "You".into(),
                actor: None,
                confidence: None,
                multiple_speakers: false,
                table_overlap: false,
                duration_ms: Some(3000),
                text: match i % 10 {
                    0 => format!("Meet at Settlement{i:06} by the harbour."),
                    1 => format!("We left the map at Settlemenx{:06}.", i - 1),
                    _ => format!("Check the supplies near signpost{i:06}."),
                },
            })
            .collect();
        let mut times = Vec::new();
        for _ in 0..5 {
            let start = Instant::now();
            let findings = scan(folder.path(), &entries, &[], &[], &references)?;
            times.push(start.elapsed());
            assert_eq!(findings.len(), 600);
            for (i, finding) in findings.iter().enumerate() {
                let line = &entries[i * 10 + 1];
                assert_eq!(finding.id, line.id);
                let expected = line.text.replace("Settlemenx", "Settlement");
                assert_eq!(
                    finding
                        .suggestion
                        .as_ref()
                        .and_then(|s| s.replacement_for(line)),
                    Some(expected.as_str())
                );
            }
        }
        times.sort();
        println!("{label}: median {:?} for 6000 rows, 10000 reference terms and 600 verified corrections", times[2]);
    }
    Ok(())
}
