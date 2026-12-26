//! Offline interchange only. No API tokens, project discovery, network
//! requests, archive extraction, attachments or provider writes.
use super::*;
use std::{fs, io::Read, path::Path};

impl Endpoint {
    pub(super) fn is_file(self) -> bool {
        matches!(self, Obsidian | LegendKeeper | WorldAnvil)
    }

    pub(in super::super) fn file_prompt(self) -> &'static str {
        if self == WorldAnvil {
            tr("Import article")
        } else {
            tr("Import Markdown")
        }
    }

    pub(in super::super) fn file_error(self) -> &'static str {
        if self == WorldAnvil {
            tr("Choose one article JSON file up to 1 MiB with an ID, title and content.")
        } else {
            tr("Choose a non-empty UTF-8 Markdown file up to 1 MiB.")
        }
    }

    pub(in super::super) fn read_file(self, path: &Path, kind: Kind) -> Option<Material> {
        match self {
            Obsidian => sources::read_markdown(path, kind),
            LegendKeeper => {
                let mut item = sources::read_markdown(path, kind)?;
                let TransferOrigin::Markdown(digest) = item.transfer_origin? else {
                    return None;
                };
                item.transfer_origin = Some(TransferOrigin::LegendKeeper(digest));
                Some(item)
            }
            WorldAnvil => read_article(path, kind),
            _ => None,
        }
    }
}

// Boromir ArticleGenericExtended (granularity 1 or higher). Explicitly
// ignore all other fields, including authors, secrets and subscriber groups.
#[derive(serde::Deserialize)]
struct Article {
    id: Uuid,
    title: String,
    content: String,
    world: Option<World>,
}

#[derive(serde::Deserialize)]
struct World {
    id: Uuid,
}

fn read_article(path: &Path, kind: Kind) -> Option<Material> {
    const LIMIT: u64 = 1024 * 1024;
    if !path.extension()?.eq_ignore_ascii_case("json") || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let path = path.canonicalize().ok()?;
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > LIMIT as usize {
        return None;
    }
    let article: Article = serde_json::from_slice(&bytes).ok()?;
    if article.id.is_nil()
        || article.title.contains(char::is_control)
        || article.content.contains('\0')
    {
        return None;
    }
    // A foreign ID on its own can never select a local update target.
    let origin = json!([
        path.to_str()?,
        article.world.map(|world| world.id),
        article.id
    ]);
    let mut item = Material::new(kind, article.title.trim().to_owned(), article.content);
    item.transfer_origin = Some(TransferOrigin::WorldAnvil(quill_sync::digest(
        origin.to_string().as_bytes(),
    )));
    item.valid().then_some(item)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_providers_offer_only_supported_directions() {
        for local in [Journal, Notebook] {
            assert!(LegendKeeper.supports(local));
            assert!(local.supports(LegendKeeper));
            assert!(WorldAnvil.supports(local));
            assert!(!local.supports(WorldAnvil));
        }
        for external in [Obsidian, LegendKeeper, WorldAnvil, Foundry] {
            assert!(!WorldAnvil.supports(external));
            assert!(!LegendKeeper.supports(external));
        }
        let mut state = Transfer::default();
        state.source(WorldAnvil);
        state.source(state.route.to);
        assert!(state.route.to != WorldAnvil);
    }

    #[test]
    fn legendkeeper_page_is_text_only_and_has_a_separate_file_identity() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("Pier.md");
        fs::write(&file, "# Pier\n\nThe **last** ferry.")?;
        let page = LegendKeeper
            .read_file(&file, Kind::Knowledge)
            .expect("page");
        let other = Obsidian.read_file(&file, Kind::Knowledge).expect("page");
        assert!(page.transfer_origin != other.transfer_origin);
        assert_eq!(sources::markdown(&page), "# Pier\n\nThe **last** ferry.\n");
        assert!(WorldAnvil.read_file(&file, Kind::Knowledge).is_none());
        Ok(())
    }

    #[test]
    fn article_import_ignores_ancillary_fields_and_binds_updates_to_file_world_and_id()
    -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("article.json");
        let mut input = json!({
            "id": Uuid::new_v4(), "title": "Beacon", "content": "[b]Tomorrow[/b]",
            "world": {"id": Uuid::new_v4()}, "author": {"name": "Excluded"},
            "secrets": ["Excluded"], "subscribergroups": [{"title": "Excluded"}],
            "state": "public", "cover": "https://example.invalid/Excluded"
        });
        let route = Route {
            from: WorldAnvil,
            to: Journal,
        };
        let read = |source: &serde_json::Value| -> StorageResult<Material> {
            fs::write(&path, serde_json::to_vec(source)?)?;
            Ok(WorldAnvil
                .read_file(&path, Kind::Knowledge)
                .expect("article"))
        };
        let mut book = Book::default();
        let item = read(&input)?;
        let copy = Plan::new(&item, route, &book).copy().expect("copy");
        assert_eq!(copy.text, "[b]Tomorrow[/b]");
        assert!(copy.author.is_none() && copy.visibility == Audience::Private && !copy.has_image);
        assert!(!serde_json::to_string(&copy)?.contains("Excluded"));
        book.items.push(copy);
        input["content"] = json!("Tonight");
        let revised = read(&input)?;
        assert!(Plan::new(&revised, route, &book).update().is_some());
        input["world"]["id"] = json!(Uuid::new_v4());
        assert!(Plan::new(&read(&input)?, route, &book).previous.is_none());
        input["world"]["id"] = serde_json::Value::Null;
        fs::write(&path, serde_json::to_vec(&input)?)?;
        assert!(WorldAnvil.read_file(&path, Kind::Knowledge).is_none());
        for invalid in [r#"{"title":"x","content":"y"}"#, "[]", "untrusted"] {
            fs::write(&path, invalid)?;
            assert!(WorldAnvil.read_file(&path, Kind::Knowledge).is_none());
        }
        Ok(())
    }
}
