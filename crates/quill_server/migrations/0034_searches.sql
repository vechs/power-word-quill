-- Personal queries only. Never save a result, role or visibility decision.
CREATE TABLE saved_searches (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    user_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    query text NOT NULL CHECK (octet_length(query) BETWEEN 1 AND 512),
    PRIMARY KEY (workspace_id,campaign_id,user_id,id),
    UNIQUE (workspace_id,campaign_id,user_id,query),
    FOREIGN KEY (workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE
);

-- A rebuildable projection, excluding revision history, word timings, audio,
-- highlight text and references. No usernames or grants are denormalised here.
CREATE TABLE transcript_search (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    ordinal bigint NOT NULL,
    entry jsonb NOT NULL,
    PRIMARY KEY (workspace_id,campaign_id,session_id,ordinal),
    FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE
);
CREATE FUNCTION pwq_project_lines(lines jsonb)
RETURNS TABLE (ordinal bigint, entry jsonb) LANGUAGE sql IMMUTABLE AS $$
    SELECT n, jsonb_build_object(
        'id',l->>'id', 'time',left(l->>'time',64), 'tag',l->>'tag',
        'speaker',left(l->>'speaker',160), 'actor',left(l->>'actor',160),
        'text',left(l->>'text',32768),
        'colours',jsonb_path_query_array(l,'$.notes[*].colour'))
    FROM jsonb_array_elements(lines) WITH ORDINALITY AS row_data(l,n)
$$;
INSERT INTO transcript_search
    SELECT s.workspace_id,s.campaign_id,s.id,p.ordinal,p.entry
    FROM sessions s CROSS JOIN LATERAL pwq_project_lines(s.body->'lines') p
    WHERE NOT s.deleted;
-- Match the speaker filter and keyset order without sorting every match.
CREATE INDEX transcript_speaker ON transcript_search
    (workspace_id,campaign_id,lower(entry->>'speaker'),session_id,ordinal);
CREATE INDEX transcript_words ON transcript_search USING gin(to_tsvector('simple',entry->>'text'));

-- Synchronise in the same transaction as every snapshot, splice, edit and
-- withdrawal. Avoid rewriting the GIN index for unchanged transcript rows.
CREATE FUNCTION pwq_sync_search() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    lines jsonb := CASE WHEN NEW.deleted THEN '[]'::jsonb ELSE NEW.body->'lines' END;
BEGIN
    DELETE FROM transcript_search WHERE
        (workspace_id,campaign_id,session_id)=(NEW.workspace_id,NEW.campaign_id,NEW.id)
        AND ordinal > coalesce(jsonb_array_length(lines),0);
    INSERT INTO transcript_search
        SELECT NEW.workspace_id,NEW.campaign_id,NEW.id,p.ordinal,p.entry
        FROM pwq_project_lines(lines) p
        LEFT JOIN transcript_search t ON (t.workspace_id,t.campaign_id,t.session_id,t.ordinal)=
            (NEW.workspace_id,NEW.campaign_id,NEW.id,p.ordinal)
        WHERE t.entry IS DISTINCT FROM p.entry
        ON CONFLICT (workspace_id,campaign_id,session_id,ordinal)
        DO UPDATE SET entry=excluded.entry;
    RETURN NEW;
END
$$;
CREATE TRIGGER sync_search AFTER INSERT OR UPDATE OF body,deleted ON sessions
    FOR EACH ROW EXECUTE FUNCTION pwq_sync_search();
