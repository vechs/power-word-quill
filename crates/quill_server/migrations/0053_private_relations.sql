-- Private graph labels must never enter a public body, edit proposal or search result.
ALTER TABLE materials ADD COLUMN private_relations jsonb NOT NULL DEFAULT '{}';
