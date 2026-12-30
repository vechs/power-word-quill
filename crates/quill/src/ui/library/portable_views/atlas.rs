//! An opt-in collection of decorations on existing private links. Never
//! import a document, create a link or infer an identity from display text.
use super::*;
use quill_core::campaigns;

#[derive(Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Record {
    Edge {
        relation: Relation,
        pin: Option<map::Pin>,
        cover: Option<String>,
    },
    Origin {
        world: Uuid,
        entry: Uuid,
    },
}

fn parse_id(s: &str) -> StorageResult<Uuid> {
    let id = Uuid::parse_str(s)?;
    if id.is_nil() || id.to_string() != s {
        return Err("Invalid atlas identity".into());
    }
    Ok(id)
}

fn decode(value: &Value) -> StorageResult<BTreeMap<String, Record>> {
    let rows = serde_json::from_value::<BTreeMap<String, Record>>(value.clone())?;
    if rows.len() > 1024 || serde_json::to_value(&rows)? != *value {
        return Err("Invalid private atlas".into());
    }
    let mut origins = BTreeSet::new();
    for (key, row) in &rows {
        let valid = match row {
            Record::Edge {
                relation,
                pin,
                cover,
            } => {
                let (a, b) = key.split_once('/').ok_or("Missing atlas target")?;
                parse_id(a)? != parse_id(b)?
                    && match (pin, cover) {
                        (None, None) => *relation != Relation::Link,
                        (Some(_), Some(hash)) => {
                            hash.len() == 64
                                && hash
                                    .bytes()
                                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
                        }
                        _ => false,
                    }
            }
            Record::Origin { world, entry } => {
                parse_id(key)? != *entry
                    && !world.is_nil()
                    && !entry.is_nil()
                    && origins.insert((*world, *entry))
            }
        };
        if !valid {
            return Err("Invalid private atlas record".into());
        }
    }
    Ok(rows)
}

// Resolve source and destination against this book only. A duplicate or
// server-owned entry cannot accidentally stand in for a private one.
fn index(book: &Book) -> BTreeMap<Uuid, usize> {
    let mut known = BTreeSet::new();
    let mut private = BTreeMap::new();
    for (i, item) in book.items.iter().enumerate() {
        if !known.insert(item.id) {
            private.remove(&item.id);
        } else if !item.id.is_nil()
            && item.author.is_none()
            && item.visibility == Audience::Private
            && item.recipients.is_empty()
        {
            private.insert(item.id, i);
        }
    }
    private
}

fn cover(item: &Material) -> Option<String> {
    let png = item.png.as_deref().filter(|s| !s.is_empty())?;
    (item.has_image && item.kind == Kind::Knowledge).then(|| quill_sync::digest(png.as_bytes()))
}

fn snapshot_of(book: &Book) -> StorageResult<Value> {
    let private = index(book);
    let mut result = BTreeMap::new();
    for (&id, &i) in &private {
        let item = &book.items[i];
        if let Some(origin) = book
            .inherited_entries
            .get(&id)
            .filter(|_| item.kind == Kind::Knowledge)
        {
            result.insert(
                id.to_string(),
                Record::Origin {
                    world: origin.world,
                    entry: origin.entry,
                },
            );
        }
        let image = (!item.pins.is_empty()).then(|| cover(item)).flatten();
        for target in &item.links {
            let Some(&other) = private.get(target) else {
                continue;
            };
            let relation = item.relation(*target);
            let pin = item.pins.get(target).copied().filter(|_| image.is_some());
            if target == &id
                || (relation == Relation::Link && pin.is_none())
                || (relation == Relation::DependsOn && book.items[other].kind != Kind::Knowledge)
            {
                continue;
            }
            result.insert(
                format!("{id}/{target}"),
                Record::Edge {
                    relation,
                    pin,
                    cover: pin.and_then(|_| image.clone()),
                },
            );
        }
        if result.len() > 1024 {
            return Err("Too many atlas annotations".into());
        }
    }
    let body = serde_json::to_value(result)?;
    decode(&body)?;
    Ok(body)
}

pub(crate) fn snapshot(folder: &Path) -> StorageResult<Value> {
    snapshot_of(&Book::read(&folder.join(BOOK))?)
}

fn endpoints(
    book: &Book,
    private: &BTreeMap<Uuid, usize>,
    key: &str,
    row: &Record,
) -> Option<(usize, Uuid)> {
    let (a, b) = key.split_once('/')?;
    let &source = private.get(&Uuid::parse_str(a).ok()?)?;
    let target = Uuid::parse_str(b).ok()?;
    let &other = private.get(&target)?;
    let item = &book.items[source];
    let Record::Edge {
        relation,
        cover: stamp,
        ..
    } = row
    else {
        return None;
    };
    (item.links.contains(&target)
        && (*relation != Relation::DependsOn || book.items[other].kind == Kind::Knowledge)
        && (stamp.is_none() || *stamp == cover(item)))
    .then_some((source, target))
}

// A device missing a document, map edition or link cannot withdraw another
// device's annotations. A lineage can only be added, never silently rewritten.
pub(crate) fn retain_unmatched(
    folder: &Path,
    body: &mut Value,
    prior: &Value,
) -> StorageResult<()> {
    if prior.is_null() {
        return Ok(());
    }
    let book = Book::read(&folder.join(BOOK))?;
    let private = index(&book);
    for (key, row) in decode(prior)? {
        if body.get(&key).is_none() && endpoints(&book, &private, &key, &row).is_none() {
            body[&key] = prior[&key].clone();
        }
    }
    decode(body)?;
    Ok(())
}

fn world_book(root: &Path, world: Uuid) -> Option<Book> {
    let catalog = campaigns::load(root).ok()?;
    let mut choices = catalog.iter().filter(|c| c.id == world);
    let name = &choices.next()?.name;
    let mut components = Path::new(name).components();
    if choices.next().is_some()
        || !matches!(components.next(), Some(std::path::Component::Normal(_)))
        || components.next().is_some()
    {
        return None;
    }
    let mut path = root.to_path_buf();
    for part in [name.as_str(), ".callnotes", BOOK] {
        path.push(part);
        if path.is_symlink() {
            return None;
        }
    }
    Book::read(&path).ok()
}

pub(crate) fn apply(
    root: &Path,
    campaign: Uuid,
    folder: &Path,
    value: &Value,
    reviewed: &Value,
) -> StorageResult<()> {
    let path = folder.join(BOOK);
    let mut book = Book::read(&path)?;
    let private = index(&book);
    let mut current = snapshot_of(&book)?;
    retain_unmatched(folder, &mut current, reviewed)?;
    if current != *reviewed {
        return Err("Atlas changed during review".into());
    }
    let mut touched = BTreeSet::new();
    let mut worlds = BTreeMap::new();
    let mut origins = BTreeMap::new();
    let rows = decode(value)?;
    // Clear removed annotations only on matched existing links.
    for (key, row) in decode(reviewed)? {
        if !rows.contains_key(&key)
            && let Some((source, target)) = endpoints(&book, &private, &key, &row)
        {
            let item = &mut book.items[source];
            item.pins.remove(&target);
            item.relations.remove(&target);
            touched.insert(source);
        }
    }
    for (key, row) in rows {
        match &row {
            Record::Edge { pin, relation, .. } => {
                let Some((source, target)) = endpoints(&book, &private, &key, &row) else {
                    continue;
                };
                let item = &mut book.items[source];
                if *relation == Relation::Link {
                    item.relations.remove(&target);
                } else {
                    item.relations.insert(target, *relation);
                }
                if let Some(pin) = pin {
                    item.pins.insert(target, *pin);
                } else {
                    item.pins.remove(&target);
                }
                touched.insert(source);
            }
            Record::Origin { world, entry } => {
                let id = parse_id(&key)?;
                let Some(&i) = private.get(&id) else { continue };
                if *world == campaign
                    || book.inherited_entries.contains_key(&id)
                    || book
                        .inherited_entries
                        .values()
                        .any(|prior| prior.world == *world && prior.entry == *entry)
                {
                    continue;
                }
                if worlds.len() >= 16 && !worlds.contains_key(world) {
                    return Err("Too many origin campaigns".into());
                }
                let source = worlds
                    .entry(*world)
                    .or_insert_with(|| world_book(root, *world));
                if let Some(source) = source
                    && let Some(origin) =
                        worlds::World::match_origin(source, *world, *entry, &book.items[i])
                {
                    origins.insert(id, origin);
                }
            }
        }
    }
    if touched.is_empty() && origins.is_empty() {
        return Ok(());
    }
    if book.drafts.iter().any(Option::is_some)
        || touched.iter().any(|&i| book.items[i].circular(&book.items))
    {
        return Err("Finish drafts and resolve circular prerequisites first".into());
    }
    let mut updates = BTreeMap::new();
    for i in touched {
        let item = &mut book.items[i];
        updates.insert(
            item.id,
            (
                std::mem::take(&mut item.pins),
                std::mem::take(&mut item.relations),
            ),
        );
    }
    book.change(&path, |fresh| {
        for item in &mut fresh.items {
            if let Some((pins, relations)) = updates.remove(&item.id) {
                item.pins = pins;
                item.relations = relations;
            }
        }
        fresh.inherited_entries.extend(origins);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pair() -> (Material, Material) {
        let mut source =
            Material::new(Kind::Knowledge, "Secret title".into(), "Private map".into());
        let mut target = Material::new(Kind::Knowledge, "Destination".into(), "Hidden".into());
        source.links.push(target.id);
        target.links.push(source.id);
        source.has_image = true;
        source.png = Some("Private cover".into());
        (source, target)
    }

    #[test]
    fn map_annotations_require_the_original_private_pair_and_cover() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path();
        let path = folder.join(BOOK);
        let campaign = Uuid::new_v4();
        let (source, target) = pair();
        let id = target.id;
        let key = format!("{}/{id}", source.id);
        let edge = json!({"relation":"appearsIn","pin":{"x":1,"y":65535},"cover":cover(&source)});
        let remote = json!({&key:edge});
        Book::default().change(&path, |b| b.items = vec![source, target])?;
        let empty = json!({});
        assert_eq!(snapshot(folder)?, empty);
        let stale = json!({&key:{"relation":"owns","pin":{"x":0,"y":0},"cover":"1".repeat(64)}});
        apply(folder, campaign, folder, &stale, &empty)?;
        assert_eq!(snapshot(folder)?, empty);
        apply(folder, campaign, folder, &remote, &empty)?;
        assert_eq!(snapshot(folder)?, remote);
        let mut local = Book::read(&path)?;
        assert_eq!(local.items[0].text, "Private map");
        assert!(apply(folder, campaign, folder, &empty, &empty).is_err());
        local.change(&path, |b| b.items[1].author = Some(Uuid::new_v4()))?;
        assert_eq!(snapshot(folder)?, empty);
        let mut preserved = empty.clone();
        retain_unmatched(folder, &mut preserved, &remote)?;
        assert_eq!(preserved, remote);
        apply(folder, campaign, folder, &stale, &preserved)?;
        assert_eq!(
            Book::read(&path)?.items[0].relation(id),
            Relation::AppearsIn
        );
        Ok(())
    }

    #[test]
    fn atlas_cannot_create_a_link_or_introduce_a_cycle() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path();
        let (a, b) = pair();
        let depends = json!({"relation":"dependsOn","pin":null,"cover":null});
        let cycle =
            json!({(format!("{}/{}",a.id,b.id)):depends,(format!("{}/{}",b.id,a.id)):depends});
        let absent = json!({(format!("{}/{}",a.id,Uuid::new_v4())):depends});
        let campaign = Uuid::new_v4();
        Book::default().change(&folder.join(BOOK), |book| book.items = vec![a, b])?;
        assert!(apply(folder, campaign, folder, &cycle, &json!({})).is_err());
        apply(folder, campaign, folder, &absent, &json!({}))?;
        assert_eq!(snapshot(folder)?, json!({}));
        Ok(())
    }

    #[test]
    fn origin_needs_an_approved_matching_local_template() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let world = campaigns::create(root.path(), "Parent", "")?;
        let child = campaigns::create(root.path(), "Campaign", "")?;
        let source = Material::new(Kind::Knowledge, "Harbour".into(), "Lighthouse".into());
        let mut copy = source.clone();
        copy.id = Uuid::new_v4();
        let body = json!({(copy.id.to_string()):{"world":world.id,"entry":source.id}});
        let folder = root.path().join(child.name).join(".callnotes");
        Book::default().change(&folder.join(BOOK), |b| b.items.push(copy))?;
        apply(root.path(), child.id, &folder, &body, &json!({}))?;
        assert_eq!(snapshot(&folder)?, json!({}));
        let approved: worlds::World = serde_json::from_value(
            json!({"entries":{(source.id.to_string()):{
            "title":source.title,"category":source.category,"text":source.text,"tags":[]}},"calendar":null}),
        )?;
        Book::default().change(
            &root.path().join(world.name).join(".callnotes").join(BOOK),
            |b| {
                b.items.push(source);
                b.world = approved;
            },
        )?;
        apply(root.path(), child.id, &folder, &body, &json!({}))?;
        assert_eq!(snapshot(&folder)?, body);
        Ok(())
    }
}
