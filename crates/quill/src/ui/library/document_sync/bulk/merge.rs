//! Explicit private download choices. Never copy grants, citations, local
//! files or secret blocks. Text and embedded image IDs travel together.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Section {
    Title,
    Body,
    Cover,
    Tags,
    Relations,
    Story,
}

impl Section {
    pub(super) const ALL: [Self; 6] = [
        Self::Title,
        Self::Body,
        Self::Cover,
        Self::Tags,
        Self::Relations,
        Self::Story,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Body => "Text and inline images",
            Self::Cover => "Cover",
            Self::Tags => "Tags",
            Self::Relations => "Relationships",
            Self::Story => "Category, status and dates",
        }
    }

    pub(super) fn differs(self, local: &Material, remote: &Material) -> bool {
        match self {
            Self::Title => local.title != remote.title,
            Self::Body => {
                local.text != remote.text || !local.images.is_empty() || !remote.images.is_empty()
            }
            Self::Cover => local.has_image || remote.has_image,
            Self::Tags => local.tags != remote.tags,
            Self::Relations => local.links != remote.related || local.relations != remote.relations,
            Self::Story => {
                local.kind == Kind::Knowledge
                    && (local.category != remote.category
                        || local.status != remote.status
                        || local.progress != remote.progress
                        || local.event_date != remote.event_date
                        || local.event_end != remote.event_end)
            }
        }
    }

    pub(super) fn retain(self, local: &Material, copy: &mut Material) {
        match self {
            Self::Title => copy.title.clone_from(&local.title),
            Self::Body => {
                copy.text.clone_from(&local.text);
                copy.images.clone_from(&local.images);
            }
            Self::Cover => {
                copy.has_image = local.has_image;
                copy.png.clone_from(&local.png);
            }
            Self::Tags => copy.tags.clone_from(&local.tags),
            Self::Relations => {
                copy.links.clone_from(&local.links);
                copy.relations.clone_from(&local.relations);
            }
            Self::Story => {
                copy.category.clone_from(&local.category);
                copy.status = local.status;
                copy.event_date.clone_from(&local.event_date);
                copy.event_end.clone_from(&local.event_end);
                copy.progress = local.progress;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_choices_keep_images_and_story_fields_together() {
        let mut local = Material::new(Kind::Knowledge, "Local".into(), "Here".into());
        local.event_date = Some("2027-01-01".into());
        local.images.push(gallery::Illustration {
            id: Uuid::new_v4(),
            alt: "A".into(),
            png: None,
        });
        local.tags.push("personal".into());
        let mut copy = Material::new(Kind::Knowledge, "Server".into(), "There".into());
        copy.event_end = Some("2027-01-02".into());
        for part in [Section::Story, Section::Tags, Section::Body] {
            assert!(part.differs(&local, &copy));
            part.retain(&local, &mut copy);
        }
        assert_eq!(copy.title, "Server");
        assert_eq!(copy.text, "Here");
        assert_eq!(local.images[0].id, copy.images[0].id);
        assert_eq!(copy.event_date, local.event_date);
        assert!(copy.event_end.is_none());
        assert_eq!(copy.tags, local.tags);
        assert!(copy.secrets.is_empty());
    }
}
