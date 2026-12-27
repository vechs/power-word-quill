-- Session markers reference stable transcript row IDs, never copied dialogue.
-- Their independent revisions do not invalidate the desktop publication base.
CREATE TABLE session_annotations (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    line_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('chapter','scene','flag')),
    revision uuid NOT NULL,
    title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 160),
    assignee uuid REFERENCES users ON DELETE SET NULL,
    resolved boolean NOT NULL DEFAULT false,
    CHECK (kind='flag' OR (assignee IS NULL AND NOT resolved)),
    PRIMARY KEY (workspace_id,campaign_id,session_id,line_id,kind),
    FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE
);

-- A withdrawn line must never acquire old markers on republication. Avoid
-- touching the transcript JSON for a session without any annotations.
CREATE FUNCTION pwq_prune_annotations() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT FROM session_annotations
               WHERE (workspace_id,campaign_id,session_id)=(NEW.workspace_id,NEW.campaign_id,NEW.id)) THEN
        DELETE FROM session_annotations
        WHERE (workspace_id,campaign_id,session_id)=(NEW.workspace_id,NEW.campaign_id,NEW.id)
        AND (NEW.deleted OR line_id NOT IN (
            SELECT (entry->>'id')::uuid FROM jsonb_array_elements(NEW.body->'lines') entry
        ));
    END IF;
    RETURN NULL;
END;
$$;

CREATE TRIGGER pwq_prune_session_annotations AFTER UPDATE OF body,deleted ON sessions
    FOR EACH ROW EXECUTE FUNCTION pwq_prune_annotations();
