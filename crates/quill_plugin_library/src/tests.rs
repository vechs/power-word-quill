use super::*;
use quill_design::plugins::{Page, Presentation, Slot};
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::tempdir;

type Test = Result<(), Box<dyn std::error::Error>>;

fn marker(library: &Library) -> Result<Page, Error> {
    library
        .pages_for("reading-marker")
        .pop()
        .ok_or(Error::Unavailable)
}

fn draft() -> Vec<String> {
    ["Example book", "Page 73", "Reading"]
        .map(str::to_owned)
        .to_vec()
}

fn installed(dir: &Path) -> Result<Library, Error> {
    let mut library = Library::open(dir)?;
    library.install("reading-marker")?;
    Ok(library)
}

#[test]
fn offline_library_supports_both_presentations_and_explicit_navigation() -> Test {
    let dir = tempdir()?;
    let mut lib = Library::open(dir.path())?;
    assert!(lib.pages().is_empty());
    assert!(!dir.path().join("library.json").exists());
    lib.install("table-checklist")?;
    lib.install("story-prompts")?;
    let pages = lib.pages();
    assert_eq!(pages.len(), 2);
    assert!(
        pages
            .iter()
            .any(|p| p.contributes(Slot::Navbar) && p.presentation == Presentation::Workspace)
    );
    assert!(
        pages
            .iter()
            .any(|p| p.contributes(Slot::Knowledge) && p.presentation == Presentation::Modal)
    );
    assert_eq!(lib.install("../other"), Err(Error::Unavailable));
    Ok(())
}

#[test]
fn only_the_original_local_form_can_save_and_private_drafts_stay_out_of_debug() -> Test {
    let dir = tempdir()?;
    let mut lib = installed(dir.path())?;
    let page = marker(&lib)?;
    assert_eq!(lib.save(&page, &[]), Err(Error::Draft));
    let mut bad = draft();
    bad[2] = "Not an option".into();
    assert_eq!(lib.save(&page, &bad), Err(Error::Draft));
    bad = draft();
    bad[0] = "x".repeat(257);
    assert_eq!(lib.save(&page, &bad), Err(Error::Draft));
    lib.save(&page, &draft())?;
    assert_eq!(lib.save(&page, &draft()), Err(Error::Stale));
    let mut reopened = Library::open(dir.path())?;
    assert!(!format!("{reopened:?}").contains("Example book"));
    assert_eq!(marker(&reopened)?.controls[1].initial, "Page 73");
    let stale = marker(&reopened)?;
    reopened.set_enabled("reading-marker", false)?;
    assert!(reopened.pages().is_empty());
    assert_eq!(reopened.save(&stale, &draft()), Err(Error::Stale));
    reopened.set_enabled("reading-marker", true)?;
    assert_eq!(marker(&reopened)?.controls[2].initial, "Reading");
    reopened.uninstall("reading-marker")?;
    reopened.install("reading-marker")?;
    assert_eq!(reopened.save(&page, &draft()), Err(Error::Stale));
    assert_eq!(marker(&reopened)?.controls[0].initial, "");
    Ok(())
}

#[test]
fn stale_handles_and_failed_writes_do_not_overwrite_another_snapshot() -> Test {
    let dir = tempdir()?;
    let mut lib = installed(dir.path())?;
    let mut old = lib.clone();
    lib.save(&marker(&lib)?, &draft())?;
    assert_eq!(old.uninstall("reading-marker"), Err(Error::Stale));
    assert_eq!(marker(&old)?.controls[0].initial, "");
    assert_eq!(
        marker(&Library::open(dir.path())?)?.controls[0].initial,
        "Example book"
    );
    let path = dir.path().join("library.json");
    fs::write(&path, b"corrupt")?;
    assert_eq!(lib.uninstall("reading-marker"), Err(Error::Invalid));
    assert_eq!(fs::read(path)?, b"corrupt");
    assert_eq!(marker(&lib)?.controls[0].initial, "Example book");
    Ok(())
}

#[test]
fn stored_fields_cannot_bypass_control_validation() -> Test {
    let dir = tempdir()?;
    let mut lib = installed(dir.path())?;
    lib.save(&marker(&lib)?, &draft())?;
    let path = dir.path().join("library.json");
    let initial: Value = serde_json::from_slice(&fs::read(&path)?)?;
    for (key, value) in [
        ("extra", json!(true)),
        ("book", json!("\0")),
        ("progress", json!("Other")),
    ] {
        let mut stored = initial.clone();
        stored["installed"]["reading-marker"]["settings"]["marker"][key] = value;
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(matches!(Library::open(dir.path()), Err(Error::Invalid)));
    }
    Ok(())
}

#[test]
fn refresh_never_updates_or_removes_an_installed_package() -> Test {
    let dir = tempdir()?;
    let mut lib = installed(dir.path())?;
    let page = marker(&lib)?;
    let original = Catalog::offline()?;
    let mut next = original.clone();
    let package = next
        .entries
        .iter_mut()
        .find(|p| p.id == "reading-marker")
        .ok_or(Error::Invalid)?;
    package.version = "10.0.0".into();
    lib.refresh(next.clone())?;
    assert!(
        lib.entries()
            .iter()
            .any(|entry| entry.id == "reading-marker" && entry.update_available)
    );
    lib.save(&page, &draft())?;
    assert_eq!(lib.refresh(original), Err(Error::Invalid));
    let mut changed = next.clone();
    for item in &mut changed.entries {
        item.publisher = "Someone else".into()
    }
    assert_eq!(lib.refresh(changed), Err(Error::Invalid));
    lib.install("reading-marker")?;
    assert_eq!(marker(&lib)?.controls[0].initial, "Example book");
    next.entries.clear();
    lib.refresh(next)?;
    let reopened = Library::open(dir.path())?;
    let entries = reopened.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].installed.as_deref(), Some("10.0.0"));
    assert!(!entries[0].update_available);
    assert_eq!(marker(&reopened)?.controls[1].initial, "Page 73");
    Ok(())
}

#[test]
fn package_integrity_is_not_a_substitute_for_validation() -> Test {
    use sha2::{Digest, Sha256};
    let index: Value = serde_json::from_slice(OFFLINE)?;
    let package = index["entries"]
        .as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .find(|entry| entry["id"] == "table-checklist")
        .ok_or(Error::Invalid)?;
    let verify = |item: Value| -> Test {
        let invalid = json!({"version":1, "entries":[item]});
        assert_eq!(
            Catalog::verify(serde_json::to_vec(&invalid)?.as_slice()),
            Err(Error::Invalid)
        );
        Ok(())
    };
    for (key, value) in [
        ("id", json!("../plugin")),
        ("version", Value::Null),
        ("publisher", json!("Untrusted\u{202e}name")),
        ("sha256", json!("bad")),
        ("script", json!("unexpected")),
    ] {
        let mut bad = package.clone();
        bad[key] = value;
        verify(bad)?;
    }
    for extra in [
        json!({"command":"unexpected"}),
        json!({"text":"data:application/octet-stream;base64,AAEC"}),
        json!({"text":"A".repeat(128)}),
        json!({"values":{"goal":"preset"}}),
        json!({"revision":2}),
        json!({"location":"campaign"}),
        json!({"component":"dashboard"}),
        json!({"component":"plan-comparison"}),
        json!({"presentation":"native-code"}),
        json!({"controls":[{"type":"text","label":"Field","key":"name","url":"https://example.invalid"}]}),
    ] {
        let mut bad = package.clone();
        let mut manifest: Value =
            serde_json::from_str(package["manifest"].as_str().ok_or(Error::Invalid)?)?;
        manifest["pages"][0]
            .as_object_mut()
            .ok_or(Error::Invalid)?
            .extend(extra.as_object().ok_or(Error::Invalid)?.clone());
        let bytes = serde_json::to_string(&manifest)?;
        let hash: String = Sha256::digest(bytes.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        bad["manifest"] = json!(bytes);
        bad["sha256"] = json!(hash);
        verify(bad)?;
    }
    let duplicate = json!({"version":1,"entries":[package,package]});
    assert_eq!(
        Catalog::verify(serde_json::to_vec(&duplicate)?.as_slice()),
        Err(Error::Invalid)
    );
    assert_eq!(
        Catalog::verify(vec![b' '; 512 * 1024 + 1].as_slice()),
        Err(Error::Invalid)
    );
    Ok(())
}

#[test]
fn refresh_rejects_non_https_and_credentialled_locations_before_network_io() {
    for url in [
        "file:///tmp/index.json",
        "http://example.invalid",
        "https://user@example.invalid",
        "https://example.invalid?key=secret",
        "https://example.invalid#fragment",
    ] {
        assert!(matches!(Catalog::fetch(url), Err(Error::Invalid)));
    }
}

#[test]
fn packaged_catalogue_is_valid() -> Result<(), Error> {
    let catalog = Catalog::offline()?;
    assert!(catalog.entries.iter().any(|entry| entry.official));
    assert!(catalog.entries.iter().any(|entry| !entry.official));
    Ok(())
}
