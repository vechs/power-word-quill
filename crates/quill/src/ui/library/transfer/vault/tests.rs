use super::*;
use std::fs;

const ROUTE: Route = Route {
    from: Obsidian,
    to: Journal,
};

fn review(root: &Path, book: &Book) -> Folder {
    let mut folder = Folder::new(Index::scan(root).expect("index"));
    folder.selected = (0..folder.index.notes.len()).collect();
    folder.pages = folder
        .index
        .load(&folder.selected, Kind::Knowledge)
        .expect("Markdown");
    folder.generation = book.generation();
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
    let index = Index::scan(root).expect("scan names only");
    assert!(index.load(&BTreeSet::new(), Kind::Note).is_none());
    assert!(index.load(&(0..25).collect(), Kind::Note).is_none());
    let pages = index
        .load(&[0, 2].into(), Kind::Note)
        .expect("only selected notes");
    assert_eq!(pages[1].links, [0].into());
    assert!(index.load(&[3].into(), Kind::Note).is_none());
    fs::write(root.join("Unselected.md"), vec![b'x'; 1024 * 1024 + 1])?;
    assert!(index.load(&[3].into(), Kind::Note).is_none());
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
    folder.pages[0].action = Decision::Update(id);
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
    folder.pages[0].action = Decision::Update(Uuid::new_v4());
    assert!(folder.save(ROUTE, &mut book, &path).is_err());
    folder.pages[0].action = Decision::Update(id);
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
    let index = Index::scan(&vault).expect("scan");
    assert_eq!(index.notes, ["Notes/Page.md"]);
    fs::rename(&notes, vault.join("Moved"))?;
    symlink(&outside, &notes)?;
    assert!(index.load(&[0].into(), Kind::Knowledge).is_none());
    Ok(())
}
