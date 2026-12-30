use super::*;
use serde_json::json;

fn fixture(root: &Path, number: usize) -> StorageResult<(Value, Uuid)> {
    let folder = root.join("Game/.callnotes");
    let vault = root.join("Vault");
    fs::create_dir_all(&vault)?;
    let session = Uuid::new_v4();
    archive::prepare_package(&folder, session)?;
    let line = Uuid::new_v4();
    archive::append_line(
        &folder,
        session,
        &json!({
            "id":line, "session":session, "sessionStart":3.0,"speaker":"Sam","actor":"Marigold",
            "time":76.0, "recordingOffset":73.0, "text":"We met Captain Kiera.", "source":"Discord"
        }),
    )?;
    Ok((
        json!({"folder":folder,"session":session,"vault":vault,"campaign":"Game",
        "number":number,"start":3.0,"date":"2026-12-03"}),
        line,
    ))
}

fn draft(section: &str, line: Uuid) -> Draft {
    Draft {
        section: section.into(),
        title: "Kiera".into(),
        markdown: "The captain arrived.".into(),
        sources: vec![line],
    }
}

#[test]
fn stages_all_sections_then_publishes_only_approved_edits() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    let vault = dir.path().join("Vault");
    let mut review = prepare(&input, |_| {
        Ok(SECTIONS.iter().map(|s| draft(s, line)).collect())
    })?;
    assert_eq!(review.files.len(), 9);
    assert!(confirm(&review).is_err());
    assert_eq!(fs::read_dir(&vault)?.count(), 0);
    fs::create_dir(vault.join("People"))?;
    fs::write(
        vault.join("People/Kiera Vale.md"),
        "---\naliases: [Captain Kiera]\n---\nPrivate body",
    )?;
    review.files[0].text = "A captain came ashore.".into();
    review.files[0].approved = true;
    assert_eq!(confirm(&review)?, 1);
    assert!(!vault.join("Power Word Quill/Generated").exists());
    let body = fs::read_to_string(vault.join(&review.files.remove(0).path))?;
    assert!(body.contains("A captain came ashore."));
    assert!(body.contains("00:01:13 · Sam · Marigold"));
    assert!(body.contains(&line.to_string()));
    assert!(body.contains("[[People/Kiera Vale|Kiera Vale]]"));
    assert!(!body.contains("Private body"));
    assert!(!body.contains("<!--"));
    let player =
        fs::read_to_string(vault.join("Player Notes/Sessions/Session 001 - 2026-12-03.md"))?;
    assert!(
        player.contains("![[Power Word Quill/Sessions/Session 001 - 2026-12-03#Session summary]]")
    );
    assert!(!player.contains("<!--"));
    for file in &mut review.files {
        file.approved = true;
        assert_eq!(
            file.path,
            format!("Power Word Quill/Generated/{}/Kiera.md", file.section)
        );
    }
    assert_eq!(confirm(&review)?, 8);
    assert!(review
        .files
        .iter()
        .all(|file| vault.join(&file.path).is_file()));
    Ok(())
}

#[test]
fn start_only_creates_empty_pair_and_never_rewrites_player_content() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    let path = bootstrap(input.clone())?;
    let player = dir
        .path()
        .join("Vault/Player Notes/Sessions/Session 001 - 2026-12-03.md");
    let player_text = fs::read_to_string(&player)? + "Player journal";
    fs::write(&player, &player_text)?;
    let before = fs::read_to_string(&path)?;
    assert!(!before.contains("Kiera"));
    let mut review = prepare(&input, |_| Ok(vec![draft("Session", line)]))?;
    assert!(review.files[0].existing && !review.files[0].conflict);
    review.files[0].approved = true;
    assert_eq!(fs::read_to_string(&path)?, before);
    confirm(&review)?;
    let after = fs::read_to_string(&path)?;
    assert!(after.contains("The captain arrived."));
    bootstrap(input)?;
    assert_eq!(fs::read_to_string(path)?, after);
    assert_eq!(fs::read_to_string(player)?, player_text);
    Ok(())
}

#[test]
fn legacy_footer_migrates_only_on_approval_without_changing_player_files() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    fs::create_dir(dir.path().join("Vault/Call Notes"))?;
    let path = bootstrap(input.clone())?;
    let player = dir
        .path()
        .join("Vault/Player Notes/Sessions/Session 001 - 2026-12-03.md");
    let player_text = fs::read_to_string(&player)? + "<!-- call-notes:old -->\nMy notes.";
    fs::write(&player, &player_text)?;
    let transcript = format!(
        "**00:01:13 · Sam**  We met Captain Kiera. ^line-{line}\n\n## References\n\nA reference.\n"
    );
    let body = fs::read_to_string(&path)?.replace(
        "[[Player Notes/",
        &format!("Old summary.\n\n# Transcript\n\n{transcript}\n[[Player Notes/"),
    );
    let marked = format!(
        "{body}<!-- call-notes-generated {} -->\n",
        hash(body.as_bytes())
    );
    fs::write(&path, &marked)?;
    let mut review = prepare(&input, |_| Ok(vec![draft("Session", line)]))?;
    assert!(!review.files[0].conflict);
    assert_eq!(fs::read_to_string(&path)?, marked);
    review.files[0].approved = true;
    confirm(&review)?;
    assert!(!fs::read_to_string(&path)?.contains("<!--"));
    assert!(fs::read_to_string(&path)?.contains(&transcript));
    let mut again = prepare(&input, |_| Ok(vec![draft("Session", line)]))?;
    again.files[0].approved = true;
    confirm(&again)?;
    assert_eq!(fs::read_to_string(&path)?.matches(&transcript).count(), 1);
    assert_eq!(fs::read_to_string(player)?, player_text);
    Ok(())
}

#[test]
fn generated_subjects_retain_other_sessions_and_replace_only_one_contribution() -> StorageResult<()>
{
    let dir = tempfile::tempdir()?;
    let (first, a) = fixture(dir.path(), 1)?;
    let (second, b) = fixture(dir.path(), 2)?;
    for (input, line, body) in [
        (&first, a, "Arrived."),
        (&second, b, "Departed."),
        (&first, a, "Docked."),
    ] {
        let mut review = prepare(input, |_| Ok(vec![draft("Characters", line)]))?;
        review.files[0].text = body.into();
        review.files[0].approved = true;
        confirm(&review)?;
    }
    let page = fs::read_to_string(
        dir.path()
            .join("Vault/Power Word Quill/Generated/Characters/Kiera.md"),
    )?;
    assert!(page.contains("Docked.") && page.contains("Departed.") && !page.contains("Arrived."));
    assert_eq!(page.matches(&a.to_string()).count(), 1);
    assert_eq!(page.matches(&b.to_string()).count(), 1);
    Ok(())
}

#[test]
fn stale_or_human_edited_files_block_all_writes() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    let session = bootstrap(input.clone())?;
    let preview = || {
        prepare(&input, |_| {
            Ok(vec![draft("Characters", line), draft("Session", line)])
        })
    };
    let mut review = preview()?;
    for file in &mut review.files {
        file.approved = true;
    }
    let original = fs::read_to_string(&session)?;
    fs::write(&session, "My own words.")?;
    assert!(confirm(&review).is_err());
    assert!(!dir.path().join("Vault/Power Word Quill/Generated").exists());
    assert_eq!(fs::read_to_string(&session)?, "My own words.");
    assert!(preview()?.files[1].conflict);
    fs::write(&session, &original)?;
    let scope = &review.scope;
    archive::append_line(
        &scope.folder,
        scope.session,
        &json!({
            "id":Uuid::new_v4(),"session":scope.session,"sessionStart":3.0,
            "speaker":"Sam","time":78.0,"text":"Another line.","source":"Discord"
        }),
    )?;
    assert!(confirm(&review).is_err());
    assert_eq!(fs::read_to_string(session)?, original);
    Ok(())
}

#[test]
fn invalid_destinations_embeds_and_invented_citations_are_rejected() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    for title in ["../Player Notes", "NUL", "file.md", "[embed]"] {
        let bad = Draft {
            title: title.into(),
            ..draft("Characters", line)
        };
        assert!(prepare(&input, |_| Ok(vec![bad])).is_err());
    }
    assert!(prepare(&input, |_| Ok(vec![draft("Items", Uuid::new_v4())])).is_err());
    let mut review = prepare(&input, |_| Ok(vec![draft("Session", line)]))?;
    review.files[0].approved = true;
    review.files[0].text = "![[Private]]".into();
    assert!(confirm(&review).is_err());
    assert_eq!(fs::read_dir(dir.path().join("Vault"))?.count(), 0);
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_substitution_cannot_redirect_confirmation() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    let mut review = prepare(&input, |_| Ok(vec![draft("Characters", line)]))?;
    review.files[0].approved = true;
    let vault = dir.path().join("Vault");
    fs::create_dir(vault.join("Power Word Quill"))?;
    fs::create_dir(vault.join("Player Notes"))?;
    std::os::unix::fs::symlink(
        vault.join("Player Notes"),
        vault.join("Power Word Quill/Generated"),
    )?;
    assert!(confirm(&review).is_err());
    assert_eq!(fs::read_dir(vault.join("Player Notes"))?.count(), 0);
    Ok(())
}

#[test]
fn rollback_respects_files_created_while_staging() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let existing = dir.path().join("old.md");
    let late = dir.path().join("new.md");
    fs::write(&existing, "Before")?;
    fs::write(&late, "Human")?;
    assert!(commit(&[
        Change {
            path: existing.clone(),
            old: Some("Before".into()),
            new: "After".into()
        },
        Change {
            path: late.clone(),
            old: None,
            new: "Generated".into()
        }
    ])
    .is_err());
    assert_eq!(fs::read_to_string(existing)?, "Before");
    assert_eq!(fs::read_to_string(late)?, "Human");
    Ok(())
}

#[test]
fn ownership_is_scoped_to_both_campaign_and_vault() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (mut input, line) = fixture(dir.path(), 1)?;
    let other = dir.path().join("Other");
    let (mut alternate, second) = fixture(&other, 2)?;
    let mut review = prepare(&input, |_| Ok(vec![draft("Characters", line)]))?;
    review.files[0].approved = true;
    confirm(&review)?;
    let relative = &review.files[0].path;
    let copy = other.join("Vault").join(relative);
    fs::create_dir_all(other.join("Vault/Power Word Quill/Generated/Characters"))?;
    fs::copy(dir.path().join("Vault").join(relative), copy)?;
    alternate["vault"] = input["vault"].clone();
    input["vault"] = json!(other.join("Vault"));
    for (scope, citation) in [(alternate, second), (input, line)] {
        let mut review = prepare(&scope, |_| Ok(vec![draft("Characters", citation)]))?;
        assert!(review.files[0].conflict);
        review.files[0].approved = true;
        assert!(confirm(&review).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "requires permission to bind loopback"]
fn configured_assistant_to_confirm_through_loopback() -> StorageResult<()> {
    configured_review(false)?;
    configured_review(true)
}

fn configured_review(knowledge: bool) -> StorageResult<()> {
    use std::time::Duration;
    use tiny_http::{Response, Server};
    let dir = tempfile::tempdir()?;
    let (mut input, line) = fixture(dir.path(), 1)?;
    let vault = dir.path().join("Vault");
    if knowledge {
        input["vault"] = Value::Null;
    }
    let server = Server::http(("127.0.0.1", 0)).expect("local fixture");
    input["provider"] = json!("llama.cpp");
    input["model"] = json!("curate-fixture");
    input["localPort"] = json!(server.server_addr().to_ip().expect("TCP").port());
    input["language"] = json!("en");
    input["key"] = json!("never-include-this");
    let worker = std::thread::spawn(move || {
        let next = || {
            server
                .recv_timeout(Duration::from_secs(5))
                .expect("receive")
                .expect("request")
        };
        let probe = next();
        assert_eq!(probe.url(), "/v1/models");
        probe
            .respond(Response::from_string(
                r#"{"data":[{"id":"curate-fixture"}]}"#,
            ))
            .expect("model list");
        let mut chat = next();
        assert_eq!(chat.url(), "/v1/chat/completions");
        let mut body = String::new();
        chat.as_reader()
            .read_to_string(&mut body)
            .expect("chat payload");
        assert!(
            !body.contains("never-include-this")
                && !body.contains(".callnotes")
                && !body.contains("/Vault")
        );
        let payload: Value = serde_json::from_str(&body).expect("request JSON");
        assert_eq!(payload["model"], "curate-fixture");
        assert!(payload.get("tools").is_none());
        let data: Value =
            serde_json::from_str(payload["messages"][1]["content"].as_str().expect("content"))
                .expect("review context");
        assert_eq!(
            data["entries"][0],
            json!([
                1,
                978_307_276_000_i64,
                "Sam",
                "Marigold",
                "unclassified",
                "We met Captain Kiera."
            ])
        );
        let text = json!({"notes":[{"section":"Session","title":"Recap","markdown":"The party met the captain.","sources":[1]}]}).to_string();
        chat.respond(Response::from_string(
            json!({"choices":[{"message":{"content":text}}]}).to_string(),
        ))
        .expect("completion");
    });
    let result = review(&input);
    worker.join().expect("model responded");
    let mut staged = result?;
    assert_eq!(staged.files.len(), 1);
    assert!(staged.files[0].citations.contains(&line.to_string()));
    assert_eq!(fs::read_dir(&vault)?.count(), 0);
    staged.files[0].approved = true;
    if knowledge {
        assert_eq!(staged.knowledge_sources()?[&line]["speaker"], "Sam");
        assert!(confirm(&staged).is_err());
        assert_eq!(fs::read_dir(&vault)?.count(), 0);
        return Ok(());
    }
    assert_eq!(confirm(&staged)?, 1);
    assert!(fs::read_to_string(vault.join(&staged.files[0].path))?
        .contains("The party met the captain."));
    Ok(())
}

#[test]
fn knowledge_review_has_no_vault_and_validates_approved_evidence() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (mut input, line) = fixture(dir.path(), 1)?;
    input.as_object_mut().expect("fixture").remove("vault");
    fs::remove_dir(dir.path().join("Vault"))?;
    let folder = Path::new(input["folder"].as_str().expect("fixture folder"));
    let session = serde_json::from_value(input["session"].clone())?;
    let other = Uuid::new_v4();
    archive::append_line(
        folder,
        session,
        &json!({"id":other,"session":session,"sessionStart":3.0,"time":96.0,"speaker":"Sam","text":"Unrelated","source":"Discord"}),
    )?;
    let mut review = prepare(&input, |_| {
        Ok(SECTIONS
            .iter()
            .map(|s| draft(s, if *s == "Session" { other } else { line }))
            .collect())
    })?;
    assert_eq!(review.files.len(), 9);
    assert!(review
        .files
        .iter()
        .all(|f| f.path.is_empty() && !f.conflict && !f.approved));
    assert!(review.knowledge_sources().is_err());
    review.files[1].approved = true;
    let rows = review.knowledge_sources()?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[&line]["actor"], "Marigold");
    let proposal = &review.files[1];
    assert!(proposal.citations.contains("00:01:13"));
    assert!(proposal.citations.contains(&format!("`{line}`")));
    assert_eq!(proposal.source_labels.len(), proposal.sources.len());
    let label = &proposal.source_labels[0];
    assert!(label.starts_with("00:01:13 · ") && label.ends_with(" · Marigold"));
    assert!(!label.contains(&line.to_string()) && !label.contains('`'));
    assert!(confirm(&review).is_err());
    assert!(bootstrap(input.clone()).is_err());
    assert!(!dir.path().join("Vault").exists());
    assert!(!folder.join("obsidian-exports.json").exists());
    review.files[1].text = "![unsafe](path)".into();
    assert!(review.knowledge_sources().is_err());
    review.files[1].text = "Revised".into();
    let package = archive::package(folder, session);
    fs::write(
        package.join("binned-entries.json"),
        serde_json::to_vec(&[line])?,
    )?;
    assert!(review.knowledge_sources().is_err());
    assert!(prepare(&input, |_| Ok(vec![draft("Lore", line)])).is_err());
    Ok(())
}

#[test]
fn vault_review_cannot_be_committed_as_a_native_batch() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let (input, line) = fixture(dir.path(), 1)?;
    let mut review = prepare(&input, |_| Ok(vec![draft("Session", line)]))?;
    review.files[0].approved = true;
    assert!(review.knowledge_sources().is_err());
    Ok(())
}
