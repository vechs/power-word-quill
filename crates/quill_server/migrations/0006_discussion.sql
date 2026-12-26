-- The desktop can share the same local UUID again after deletion. Retain
-- only its last revision to reject delayed writes from an older audience.
CREATE TABLE deleted_material_versions (
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
    campaign_id uuid, material_id uuid, version bigint NOT NULL,
    PRIMARY KEY (workspace_id, campaign_id, material_id)
);

-- Discussion shares the material's audience and lifetime. The composite key
-- also prevents a reply from pointing to a different campaign or material.
CREATE TABLE material_comments (
    workspace_id uuid, campaign_id uuid, material_id uuid, id uuid,
    author uuid NOT NULL REFERENCES users,
    seq bigint NOT NULL CHECK (seq > 0),
    reply_to uuid,
    body text NOT NULL CHECK (octet_length(body) BETWEEN 1 AND 4096),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (workspace_id, campaign_id, material_id, id),
    UNIQUE (workspace_id, campaign_id, material_id, seq),
    FOREIGN KEY (workspace_id, campaign_id, material_id) REFERENCES materials ON DELETE CASCADE,
    FOREIGN KEY (workspace_id, campaign_id, material_id, reply_to) REFERENCES material_comments,
    CHECK (reply_to <> id)
);
CREATE TABLE material_reactions (
    workspace_id uuid, campaign_id uuid, material_id uuid,
    author uuid REFERENCES users, emoji text CHECK (octet_length(emoji) BETWEEN 1 AND 16),
    PRIMARY KEY (workspace_id, campaign_id, material_id, author, emoji),
    FOREIGN KEY (workspace_id, campaign_id, material_id) REFERENCES materials ON DELETE CASCADE
);

-- Protect the audience at every write site, including removal of a selected
-- member. Reordering the same recipient set leaves the conversation intact.
CREATE FUNCTION reset_material_discussion() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM material_comments
    WHERE workspace_id = OLD.workspace_id AND campaign_id = OLD.campaign_id AND material_id = OLD.id;
    DELETE FROM material_reactions
    WHERE workspace_id = OLD.workspace_id AND campaign_id = OLD.campaign_id AND material_id = OLD.id;
    RETURN NEW;
END;
$$;
CREATE TRIGGER reset_material_discussion AFTER UPDATE OF visibility, recipients ON materials
FOR EACH ROW WHEN (
    OLD.visibility <> NEW.visibility OR NOT (
        OLD.recipients @> NEW.recipients AND NEW.recipients @> OLD.recipients
    )
) EXECUTE FUNCTION reset_material_discussion();
