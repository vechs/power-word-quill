//! Original-session-only names. The private list never extends the campaign
//! vocabulary, actor defaults or suggestions for other sessions.
use super::*;
use std::{fs, io::Read};

const LIMIT: u64 = 256 * 1024;

/// Return the temporary speakers of this one original recording. Absent or
/// malformed private metadata provides no evidence for attribution.
pub fn session_guests(folder: &Path, session: Uuid) -> Vec<String> {
    let package = archive::package(folder, session);
    let path = package.join("session-guests.json");
    if !fs::symlink_metadata(package).is_ok_and(|m| m.is_dir())
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
    {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    if file.take(LIMIT + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > LIMIT {
        return Vec::new();
    }
    let Ok(names) = serde_json::from_slice::<Vec<String>>(&bytes) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    for name in &names {
        let key = name.to_lowercase();
        if name.trim() != name
            || name.is_empty()
            || name.chars().count() > 80
            || name.chars().any(char::is_control)
            || key.starts_with("discord:")
            || matches!(key.as_str(), "you" | "microphone" | "discord speaker")
            || !seen.insert(key)
        {
            return Vec::new();
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_evidence_never_crosses_sessions_or_enriches_vocabulary() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let first = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 12.,
            table_overlap: false,
            multiple_speakers: false,
            confidence: Some(0.4),
            speaker: "Cameron".into(),
            actor: None,
            text: "Ask Cameros.".into(),
            duration_ms: Some(1200),
        };
        let mut second = first.clone();
        second.id = Uuid::new_v4();
        second.session = Uuid::new_v4();
        second.time += 60.;
        let package = archive::prepare_package(root.path(), first.session)?;
        let path = package.join("session-guests.json");
        fs::write(&path, br#"["CAMERON"]"#)?;
        assert_eq!(session_guests(root.path(), first.session), ["CAMERON"]);
        assert!(session_guests(root.path(), second.session).is_empty());
        let entries = [first, second];
        let scan_all = || {
            scan(
                root.path(),
                &entries,
                &["Fern".into()],
                &[],
                &Library::default(),
            )
        };
        let findings = scan_all()?;
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].id, entries[0].id);
        assert!(!findings[0].issues.contains(&Issue::Speaker));
        assert!(findings[0].issues.contains(&Issue::Confidence));
        assert!(findings[1].issues.contains(&Issue::Speaker));
        assert!(findings.iter().all(|f| f.suggestion.is_none()));
        for bad in [
            r#"["Cameron","cameron"]"#,
            r#"["discord:123456789012345678"]"#,
            "broken",
        ] {
            fs::write(&path, bad)?;
            assert!(session_guests(root.path(), entries[0].session).is_empty());
            assert!(scan_all()?[0].issues.contains(&Issue::Speaker));
        }
        fs::write(&path, vec![b' '; (LIMIT + 1) as usize])?;
        assert!(session_guests(root.path(), entries[0].session).is_empty());
        #[cfg(unix)]
        {
            fs::remove_file(&path)?;
            let other = root.path().join("other.json");
            fs::write(&other, br#"["Cameron"]"#)?;
            std::os::unix::fs::symlink(other, &path)?;
            assert!(session_guests(root.path(), entries[0].session).is_empty());
        }
        Ok(())
    }
}
