use super::*;
use std::fs;

const ROUTE: Route = Route {
    from: Obsidian,
    to: Journal,
};

fn review(root: &Path, book: &Book) -> Folder {
    let index = Index::scan(root, Obsidian).expect("index");
    let mapped = index.mapped(&Folder::saved_identities(ROUTE, book));
    let mut folder = Folder::new(index, mapped);
    folder.selected = (0..folder.index.notes.len()).collect();
    let pages = folder
        .index
        .load(&folder.selected, Kind::Knowledge)
        .expect("Markdown");
    folder.begin_review(pages, ROUTE, book);
    folder
}

#[test]
fn selective_import_maps_only_chosen_notes_and_explicitly_attached_clean_png() -> StorageResult<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Notebook.json");
    let root = dir.path().join("Vault");
    fs::create_dir_all(root.join("Locations"))?;
    fs::create_dir_all(root.join(".obsidian"))?;
    fs::write(root.join(".obsidian/Config.md"), "hidden")?;
    fs::write(root.join("Locations/Port.md"), "# Harbour\n[[Actor]]")?;
    fs::write(root.join("Other.md"), "Skipped")?;
    let body = "[[Locations/Port#Gate|pier]] [[Other]] ![[Cover.png|100]] [[Actor]] [[../Outside]] ![[https://example.invalid/cover.png]]";
    fs::write(root.join("Actor.md"), body)?;
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 1, 1);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&[0])?;
    data.extend_from_slice(b"hidden trailer");
    fs::write(root.join("Cover.png"), &data)?;
    let mut book = Book::default();
    let mut folder = review(&root, &book);
    assert_eq!(
        folder.index.notes,
        ["Actor.md", "Locations/Port.md", "Other.md"]
    );
    assert!(folder.save(ROUTE, &mut book, &path).is_err() && !path.exists());
    assert!(folder.pages[0].cover.is_none());
    assert_eq!(folder.pages[0].images.len(), 1);
    folder.pages[0].action = Decision::Copy;
    folder.pages[1].action = Decision::Copy;
    let image = *folder.pages[0].images.first().expect("cover");
    folder.pages[0].cover = Some((image, folder.index.cover(image).expect("clean")));
    let ids = folder.save(ROUTE, &mut book, &path)?;
    assert_eq!(ids.len(), 2);
    assert_eq!(book.generation(), 1);
    let saved = Book::read(&path)?;
    let actor = &saved.items[0];
    let port = &saved.items[1];
    assert_eq!(port.category, "Location");
    assert_eq!(actor.links, [port.id]);
    assert_eq!(port.links, [actor.id]);
    assert!(actor.has_image && !port.has_image);
    let clean = STANDARD.decode(actor.png.as_ref().expect("included"))?;
    assert!(!clean.ends_with(b"hidden trailer"));
    assert_eq!(actor.text, body);
    assert_eq!(fs::read_to_string(root.join("Actor.md"))?, body);
    assert_eq!(fs::read(root.join("Cover.png"))?, data);
    assert!(!fs::read_to_string(&path)?.contains(root.to_string_lossy().as_ref()));
    Ok(())
}

#[test]
fn title_collisions_ambiguous_stems_and_unselected_files_cannot_redirect_links() -> StorageResult<()>
{
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for name in ["A", "B"] {
        fs::create_dir(root.join(name))?;
        fs::write(root.join(name).join("Page.md"), "# Same\nDifferent")?;
    }
    fs::write(
        root.join("Notes.md"),
        "[[Page]] [[A/Page.md]] [[B/Page]] [[../Page]] [[Unselected]]",
    )?;
    fs::write(root.join("Unselected.md"), [0xff])?;
    let index = Index::scan(root, Obsidian).expect("scan names only");
    assert!(index.load(&BTreeSet::new(), Kind::Note).is_err());
    assert!(index.load(&(0..25).collect(), Kind::Note).is_err());
    let pages = index
        .load(&[0, 2].into(), Kind::Note)
        .expect("only selected notes");
    assert_eq!(pages[1].links, [0].into());
    assert!(index.load(&[3].into(), Kind::Note).is_err());
    fs::write(root.join("Unselected.md"), vec![b'x'; 1024 * 1024 + 1])?;
    assert!(index.load(&[3].into(), Kind::Note).is_err());
    Ok(())
}

#[test]
fn updates_keep_local_links_and_drafts_and_require_the_reviewed_book_generation()
-> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("Notebook.json");
    let note = root.join("Quest.md");
    fs::write(&note, "Old")?;
    let mut book = Book::default();
    let mut folder = review(root, &book);
    folder.pages[0].action = Decision::Copy;
    folder.save(ROUTE, &mut book, &path)?;
    let id = book.items[0].id;
    fs::write(&note, "Revised")?;
    let mut folder = review(root, &book);
    folder.pages[0].action = Decision::Update(id, [false, true]);
    let mut stale = Book::read(&path)?;
    book.change(&path, |b| {
        b.items[0].tags.push("mine".into());
        b.drafts[1] = Some(b.items[0].clone());
    })?;
    assert!(folder.save(ROUTE, &mut stale, &path).is_err());
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    folder.generation = book.generation();
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    assert_eq!(book.items[0].text, "Old");
    assert!(book.claims.is_empty());
    book.change(&path, |b| {
        b.drafts[1] = Some(Material::new(
            Kind::Knowledge,
            "Other".into(),
            "Draft".into(),
        ))
    })?;
    folder.generation = book.generation();
    folder.pages[0].action = Decision::Update(Uuid::new_v4(), [false, true]);
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    folder.pages[0].action = Decision::Update(id, [false, true]);
    folder.save(ROUTE, &mut book, &path)?;
    assert_eq!(book.items.len(), 1);
    assert_eq!(book.items[0].id, id);
    assert_eq!(book.items[0].text, "Revised");
    assert_eq!(Book::read(&path)?.claims[&id].len(), 1);
    assert_eq!(book.items[0].tags, ["mine"]);
    assert_eq!(book.drafts[1].as_ref().expect("untouched").text, "Draft");
    Ok(())
}

#[cfg(unix)]
#[test]
fn ignores_links_and_rejects_a_directory_replaced_after_selection() -> StorageResult<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let vault = dir.path().join("Vault");
    let notes = vault.join("Notes");
    let outside = dir.path().join("Outside");
    fs::create_dir_all(&notes)?;
    fs::create_dir(&outside)?;
    fs::write(outside.join("Page.md"), "Outside")?;
    fs::write(notes.join("Page.md"), "Inside")?;
    symlink(&outside, vault.join("Directory"))?;
    symlink(outside.join("Page.md"), vault.join("Link.md"))?;
    let index = Index::scan(&vault, Obsidian).expect("scan");
    assert_eq!(index.notes, ["Notes/Page.md"]);
    fs::rename(&notes, vault.join("Moved"))?;
    symlink(&outside, &notes)?;
    assert!(index.load(&[0].into(), Kind::Knowledge).is_err());
    Ok(())
}

#[test]
fn markdown_links_are_relative_and_cannot_select_unrelated_files() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("A"))?;
    fs::create_dir(root.join("B"))?;
    fs::write(root.join("A/Cover.png"), "never opened")?;
    fs::write(root.join("A/Same.md"), "Local")?;
    fs::write(root.join("B/Same.md"), "Other")?;
    fs::write(root.join("Same.md"), "Top")?;
    fs::write(root.join("B/Blue Lamp.md"), "Light")?;
    let body = "[local](Same.md) [parent](../Same.md) [pier](../B/Blue%20Lamp.md#Door) ![map](./Cover.png) [[Same]]";
    fs::write(root.join("A/Note.md"), body)?;
    let folder = review(root, &Book::default());
    let first = &folder.pages[0];
    assert_eq!(first.item.text, body);
    assert_eq!(first.images.len(), 1);
    assert!(first.cover.is_none());
    assert_eq!(first.links, [1, 2, 4].into());
    assert_eq!(first.mentions, 5);
    let invalid = [
        "../..//Same.md",
        "../../Same.md",
        "%2e%2e/Same.md",
        "..%2FSame.md",
        "Same.md?",
        "/Same.md",
        "../A%5cSame.md",
        "%00Same.md",
        "file:///Same.md",
        "https://example.invalid/Same.md",
        "../B/%2",
        "../B/.hidden",
        "%ff",
        "%+a",
        "../B/Blue%20Lamp.md?x",
        "B/Same.md",
        "..",
        "./",
        "",
        "Cover.png",
    ]
    .map(|target| format!("[invalid]({target})"))
    .join(" ");
    fs::write(
        root.join("A/Note.md"),
        format!("{invalid} ![image](Same.md)"),
    )?;
    let folder = review(root, &Book::default());
    assert!(folder.pages[0].links.is_empty() && folder.pages[0].images.is_empty());
    Ok(())
}

#[test]
fn bracketed_markdown_destinations_map_only_selected_names_inside_the_root() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("A"))?;
    fs::create_dir(root.join("B"))?;
    fs::write(root.join("B/Blue (West).md"), "Pier")?;
    fs::write(root.join("B/Blue (West).png"), "never opened")?;
    let path = root.join("A/Note.md");
    let body = "[pier](<../B/Blue (West).md#Docks>) ![map](<../B/Blue (West).png>)";
    fs::write(&path, body)?;
    let folder = review(root, &Book::default());
    let first = &folder.pages[0];
    assert_eq!(first.item.text, body);
    assert_eq!(first.links, [1].into());
    assert_eq!(first.images.len(), 1);
    assert!(first.cover.is_none());
    let single = folder
        .index
        .load(&[0].into(), Kind::Knowledge)
        .expect("single");
    assert!(single[0].links.is_empty());
    let invalid = [
        "<../../B/Blue (West).md>",
        "<%2e%2e/B/Blue (West).md>",
        "<..%2fB/Blue (West).md>",
        "<../B/Blue (West).md?query>",
        "<../B/Blue (West).md>suffix",
        "<https://example.invalid/B/Blue (West).md>",
        "../B/Blue (West).md",
        "<../B/Blue (West).md",
    ]
    .map(|raw| format!("[ignored]({raw})"))
    .join("\n");
    fs::write(path, invalid)?;
    let folder = review(root, &Book::default());
    assert!(folder.pages[0].links.is_empty());
    Ok(())
}

#[test]
fn link_existing_requires_explicit_unique_origin_and_keeps_local_edits_and_access()
-> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("Notebook.json");
    fs::write(root.join("Actor.md"), "Local")?;
    let mut book = Book::default();
    let mut folder = review(root, &book);
    folder.pages[0].action = Decision::Copy;
    folder.save(ROUTE, &mut book, &path)?;
    let id = book.items[0].id;
    book.set_tool_access(&path, id, true, true)?;
    fs::write(root.join("Actor.md"), "Other")?;
    fs::write(root.join("Quest.md"), "Meet [the actor](Actor.md)")?;
    let mut folder = review(root, &book);
    folder.pages[1].action = Decision::Copy;
    assert!(folder.links(&folder.pages[1]).is_empty());
    folder.pages[0].action = Decision::Link(Uuid::new_v4());
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    folder.pages[0].action = Decision::Link(id);
    assert_eq!(folder.links(&folder.pages[1]), [id]);
    let changed = folder.save(ROUTE, &mut book, &path)?;
    assert_eq!(changed.len(), 1);
    assert!(!changed.contains(&id));
    assert_eq!(book.items.len(), 2);
    assert_eq!(book.items[0].links, [id]);
    assert_eq!(book.items[1].text, "Local");
    assert!(book.claims.is_empty() && book.tool_access.contains_key(&id));
    let mut duplicate = book.items[1].clone();
    duplicate.id = Uuid::new_v4();
    book.save(&path, duplicate, 1)?;
    let mut folder = review(root, &book);
    folder.pages[0].action = Decision::Link(id);
    folder.pages[1].action = Decision::Copy;
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    assert_eq!(book.items.len(), 3);
    Ok(())
}

#[test]
fn provider_batches_use_the_same_origins_as_single_files_and_never_follow_links()
-> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("Locations");
    fs::create_dir(&root)?;
    let path = dir.path().join("Notebook.json");
    let body = "Meet [[Actor]] at the pier. ![[Cover.png]]";
    fs::write(
        root.join("Beacon.md"),
        format!("\u{feff}Pier\r\n====\r\n{body}"),
    )?;
    fs::write(root.join("Actor.md"), "Actor")?;
    fs::write(root.join("Cover.png"), "not an image")?;
    let json = json!({
        "id": Uuid::new_v4(), "title": "Pier", "content": body, "world": {"id": Uuid::new_v4()},
        "secrets": ["ignored"], "cover": "ignored", "tags": "ignored"
    });
    fs::write(root.join("Beacon.json"), format!("\u{feff}{json}"))?;
    fs::write(
        root.join("Actor.json"),
        serde_json::to_vec(&json!({
            "id": Uuid::new_v4(), "title": "Actor", "content": "Actor"
        }))?,
    )?;
    let mut book = Book::default();
    for source in [LegendKeeper, WorldAnvil] {
        let route = Route {
            from: source,
            to: Journal,
        };
        let mut folder = Folder::new(
            Index::scan(&root, source).expect("source files"),
            BTreeSet::new(),
        );
        assert_eq!(folder.index.notes.len(), 2);
        assert!(folder.index.image_name(0).is_none());
        folder.selected.extend([0, 1]);
        folder.generation = book.generation();
        folder.pages = folder
            .index
            .load(&folder.selected, Kind::Knowledge)
            .expect("pages");
        for page in &mut folder.pages {
            assert!(page.action == Decision::Skip);
            let file = root.join(&folder.index.notes[page.index]);
            let single = source.read_file(&file, Kind::Knowledge).expect("single");
            assert!(single.transfer_origin == page.item.transfer_origin);
            assert!(
                page.links.is_empty() && page.images.is_empty() && page.item.sources.is_empty()
            );
            assert_eq!(page.item.category, "Lore");
            assert!(Plan::new(&page.item, route, &book).previous.is_none());
            page.action = Decision::Copy;
        }
        assert!(folder.save(ROUTE, &mut book, &path).is_err());
        assert_eq!(folder.save(route, &mut book, &path)?.len(), 2);
        assert_eq!(book.items[1].title, "Pier");
        assert_eq!(book.items[1].text, body);
        assert!(book.items[1].links.is_empty() && book.items[1].images.is_empty());
        let id = book.items[1].id;
        let mut incoming = source
            .read_file(&root.join(&folder.index.notes[1]), Kind::Knowledge)
            .expect("single");
        incoming.text.push_str(" revised");
        assert_eq!(
            Plan::new(&incoming, route, &book)
                .update([true; 2])
                .expect("update")
                .id,
            id
        );
    }
    assert_eq!(book.items.len(), 4);
    assert!(!fs::read_to_string(&path)?.contains("ignored"));
    Ok(())
}

#[test]
fn provider_selection_reports_the_bad_file_and_never_substitutes_another_format()
-> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("Actor.json"),
        serde_json::to_vec(&json!({
            "id": Uuid::new_v4(), "title": "Actor", "content": "Actor"
        }))?,
    )?;
    let invalid = root.join("List.json");
    fs::write(&invalid, "[]")?;
    let index = Index::scan(root, WorldAnvil).expect("index");
    let result = index.load(&[0, 1].into(), Kind::Note);
    assert!(matches!(result, Err(LoadError::File(1))));
    assert_eq!(
        index
            .load(&[0].into(), Kind::Note)
            .expect("recovered")
            .len(),
        1
    );
    assert!(Index::scan(root, LegendKeeper).is_none());
    assert!(Index::scan(root, Journal).is_none());
    for broken in [
        json!({"id": Uuid::new_v4(), "title": "Actor", "content": "Actor", "success": false}),
        json!({"id": Uuid::new_v4(), "title": "Actor", "content": "Actor", "world": {"id": Uuid::nil()}}),
        json!({"id": Uuid::nil(), "title": "Actor", "content": "Actor"}),
    ] {
        fs::write(&invalid, serde_json::to_vec(&broken)?)?;
        assert!(WorldAnvil.read_file(&invalid, Kind::Note).is_none());
        assert!(index.load(&[1].into(), Kind::Note).is_err());
    }
    Ok(())
}

#[test]
fn a_staged_folder_update_preserves_the_unselected_field_until_explicit_save() -> StorageResult<()>
{
    let root = tempfile::tempdir()?;
    let note = root.path().join("Pier.md");
    let path = root.path().join("Notebook.json");
    fs::write(&note, "# Pier\nOld timetable")?;
    let mut book = Book::default();
    let mut first = review(root.path(), &book);
    first.pages[0].action = Decision::Copy;
    first.save(ROUTE, &mut book, &path)?;
    let saved = book.items[0].id;
    fs::write(&note, "# New pier\nNew timetable")?;
    let mut folder = review(root.path(), &book);
    let source = folder.review_item(book.generation()).expect("item").key();
    folder.stage_update((false, Uuid::new_v4()), saved, [true, true]);
    assert!(folder.pages[0].action == Decision::Skip);
    folder.stage_update(source, saved, [false, false]);
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    folder.stage_update(source, saved, [false, true]);
    assert_eq!(Book::read(&path)?.items[0].text, "Old timetable");
    folder.save(ROUTE, &mut book, &path)?;
    let verified = Book::read(&path)?;
    assert_eq!(verified.items[0].id, saved);
    assert_eq!(verified.items[0].title, "Pier");
    assert_eq!(verified.items[0].text, "New timetable");
    assert_eq!(fs::read_to_string(note)?, "# New pier\nNew timetable");
    Ok(())
}

#[test]
fn saved_copy_filter_uses_exact_location_provider_and_private_destination() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("Other"))?;
    fs::write(root.join("Page.md"), "Initial text")?;
    fs::write(root.join("Other/Page.md"), "Initial text")?;
    let mut book = Book::default();
    let mut folder = review(root, &book);
    assert!(folder.mapped.is_empty());
    folder.pages[0].action = Decision::Copy;
    folder.save(ROUTE, &mut book, &root.join("Notebook.json"))?;
    assert_eq!(folder.index.notes[0], "Other/Page.md");
    // An invalid edit still appears in the filter. Discovery never opens it.
    fs::write(root.join("Other/Page.md"), [0xff])?;
    let index = Index::scan(root, Obsidian).expect("index");
    assert_eq!(
        index.mapped(&Folder::saved_identities(ROUTE, &book)),
        [0].into()
    );
    assert!(index.load(&[0].into(), Kind::Knowledge).is_err());
    for route in [
        Route {
            to: Notebook,
            ..ROUTE
        },
        Route {
            from: LegendKeeper,
            ..ROUTE
        },
    ] {
        assert!(Folder::saved_identities(route, &book).is_empty());
    }
    book.items[0].author = Some(Uuid::new_v4());
    assert!(Folder::saved_identities(ROUTE, &book).is_empty());
    Ok(())
}

#[test]
fn repeating_a_linked_vault_review_preserves_both_ids_and_backlinks() -> StorageResult<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("Selection");
    let path = dir.path().join("Notebook.json");
    fs::create_dir(&root)?;
    let note = root.join("Beacon.md");
    fs::write(&note, "# Lighthouse\nSee [[Keeper]]")?;
    fs::write(root.join("Keeper.md"), "At [[Beacon]]")?;
    let mut book = Book::default();
    let mut folder = review(&root, &book);
    assert!(folder.pages.iter().all(|p| p.preview == Preview::New));
    for page in &mut folder.pages {
        page.action = Decision::Copy;
    }
    let beacon = folder.pages[0].item.id;
    let keeper = folder.pages[1].item.id;
    folder.save(ROUTE, &mut book, &path)?;

    for i in 1..=2 {
        let edited = format!("# Beacon {i}\nReview {i} with [[Keeper]]");
        fs::write(&note, &edited)?;
        let before = fs::read(&path)?;
        let mut book = Book::read(&path)?;
        let mut folder = review(&root, &book);
        assert_eq!(folder.mapped, [0, 1].into());
        assert_eq!(folder.pages[0].preview, Preview::Changes([true, true]));
        assert_eq!(folder.pages[1].preview, Preview::Current);
        assert!(folder.pages.iter().all(|p| p.action == Decision::Skip));
        folder.stage_update(folder.pages[0].item.key(), beacon, [true, true]);
        assert_eq!(fs::read(&path)?, before);
        assert_eq!(folder.save(ROUTE, &mut book, &path)?, [beacon].into());
        assert_eq!(fs::read_to_string(&note)?, edited);
        let saved = Book::read(&path)?;
        assert_eq!(saved.items.len(), 2);
        assert_eq!(saved.items[0].id, beacon);
        assert_eq!(saved.items[0].links, [keeper]);
        assert_eq!(saved.items[1].id, keeper);
        assert_eq!(saved.items[1].links, [beacon]);
        let again = review(&root, &saved);
        assert!(
            again
                .pages
                .iter()
                .all(|p| p.preview == Preview::Current && !p.action.writes())
        );
    }

    let mut saved = Book::read(&path)?;
    let mut duplicate = saved.items[0].clone();
    duplicate.id = Uuid::new_v4();
    saved.items.push(duplicate);
    assert_eq!(review(&root, &saved).pages[0].preview, Preview::Conflict);
    Ok(())
}
