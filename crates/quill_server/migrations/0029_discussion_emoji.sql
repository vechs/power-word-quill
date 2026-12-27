-- A null target preserves existing reactions on the whole material.
ALTER TABLE material_reactions
    DROP CONSTRAINT material_reactions_pkey,
    DROP CONSTRAINT material_reactions_emoji_check,
    ADD COLUMN comment_id uuid,
    ADD CHECK (octet_length(emoji) BETWEEN 1 AND 128),
    ADD FOREIGN KEY (workspace_id,campaign_id,material_id,comment_id)
        REFERENCES material_comments ON DELETE CASCADE;
CREATE UNIQUE INDEX material_reactions_note ON material_reactions
    (workspace_id,campaign_id,material_id,author,emoji) WHERE comment_id IS NULL;
CREATE UNIQUE INDEX material_reactions_post ON material_reactions
    (workspace_id,campaign_id,material_id,comment_id,author,emoji) WHERE comment_id IS NOT NULL;

CREATE TABLE campaign_emojis (
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
    campaign_id uuid,
    name text CHECK (name ~ '^[a-z0-9_-]{1,24}$'),
    png text NOT NULL CHECK (octet_length(png) BETWEEN 1 AND 32768),
    PRIMARY KEY (workspace_id,campaign_id,name)
);
