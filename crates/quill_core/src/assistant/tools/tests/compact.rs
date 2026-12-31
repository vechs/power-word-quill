//! The same query runs against the full and compact MCP pages. No model, external
//! service or real campaign is needed to check evidence and backlink fidelity.
use super::*;

fn fixture_id(n: u32) -> Uuid {
    let hash = ring::digest::digest(&ring::digest::SHA256, &n.to_be_bytes());
    Uuid::from_slice(&hash.as_ref()[..16]).expect("16 bytes")
}

const QUOTE: &str = "The beacon flashes twice at midnight.";

fn seed(folder: &Path, base: u32) -> StorageResult<()> {
    let session = fixture_id(base);
    let package = archive::prepare_package(folder, session)?;
    for i in 1..=32 {
        // The same quote recurs in character, in table talk and in the Bin.
        let (tag, text) = match i {
            7 => ("ooc", "Uncorrected speech"),
            8 | 9 => ("ic", QUOTE),
            10 => ("ooc", QUOTE),
            _ => ("ic", "The beacon flashes once at dawn."),
        };
        archive::append_line(
            folder,
            session,
            &json!({
                "session":session,"id":fixture_id(base+i),"time":base+i,"tag":tag,
                "speaker":"Mira","actor":"Vale","text":text
            }),
        )?;
    }
    let edit = json!({"lineID":fixture_id(base+7),"record":{"type":"correction",
        "speaker":"Robin","actor":"Nettle","tag":"ic","text":QUOTE}});
    archive::append(
        &package.join("feed-journal.jsonl"),
        format!("{edit}\n").as_bytes(),
        true,
    )?;
    archive::write_json(
        &package.join("binned-entries.json"),
        &json!([fixture_id(base + 9)]),
    )?;
    Ok(())
}

#[test]
fn compact_dialogue_across_sessions() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let folder = dir.path().join("Game/.callnotes");
    let registry = Registry::campaign(&folder);
    let mut full = Vec::new();
    let mut compact = Vec::new();
    for base in [100, 200, 300] {
        seed(&folder, base)?;
    }
    for base in [100, 200, 300] {
        let session = fixture_id(base);
        let args = json!({"session":session});
        let reference = registry.call("read_session", &args)?;
        let dialogue = registry.call("read_dialogue", &args)?;
        let rows = dialogue["entries"].as_array().expect("speech rows");
        assert_eq!(rows.len(), 31);
        assert_eq!(
            rows[6],
            json!([
                7,
                978_307_200_000_i64 + 1000 * i64::from(base + 7),
                "Robin",
                "Nettle",
                "ic",
                QUOTE
            ])
        );
        assert!(!dialogue.to_string().contains("Uncorrected"));
        let expected = reference["entries"]
            .as_array()
            .expect("raw entries")
            .iter()
            .rev()
            .filter(|r| r["text"] == QUOTE && r["tag"] == "ic")
            .map(|r| r["id"].clone())
            .collect::<Vec<_>>();
        assert_eq!(
            expected,
            vec![json!(fixture_id(base + 8)), json!(fixture_id(base + 7))]
        );
        let positions = rows
            .iter()
            .rev()
            .filter(|r| r[5] == QUOTE && r[4] == "ic")
            .map(|r| r[0].clone())
            .collect::<Vec<_>>();
        let resolve = |owner, selected: Value| {
            registry.call(
                "resolve_dialogue",
                &json!({"session":owner,"revision":dialogue["revision"],"positions":selected}),
            )
        };
        let result = resolve(session, json!(positions))?;
        assert_eq!(result["session"], json!(session));
        let ids = result["entries"]
            .as_array()
            .expect("backlinks")
            .iter()
            .map(|r| r["id"].clone())
            .collect::<Vec<_>>();
        assert_eq!(ids, expected);
        for id in expected {
            assert!(!dialogue.to_string().contains(id.as_str().expect("id")));
        }
        assert!(resolve(session, json!([7, 7])).is_err());
        assert!(resolve(session, json!([7, 32])).is_err());
        assert!(resolve(fixture_id(if base == 100 { 200 } else { 100 }), json!([7])).is_err());
        if base == 300 {
            archive::move_session(&folder, session, true)?;
        } else {
            archive::write_json(
                &archive::package(&folder, session).join("binned-entries.json"),
                &json!([fixture_id(base + 9), fixture_id(base + 7)]),
            )?;
        }
        assert!(resolve(session, json!([7, 8])).is_err());
        full.push(reference);
        compact.push(dialogue);
    }
    let (raw, wire) = (json!(full), json!(compact));
    assert!(wire.to_string().len() * 2 < raw.to_string().len());
    if std::env::var_os("PWQ_MEASURE_SYNTHETIC_DIALOGUE").is_some() {
        println!("PWQ_MCP_RAW {raw}");
        println!("PWQ_MCP_COMPACT {wire}");
    }
    Ok(())
}
