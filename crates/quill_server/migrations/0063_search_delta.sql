-- Keep full rebuilds and incremental writes on exactly the same allowlist.
CREATE FUNCTION pwq_project_line(l jsonb) RETURNS jsonb LANGUAGE sql IMMUTABLE AS $$
    SELECT jsonb_build_object(
        'id',l->>'id', 'time',left(l->>'time',64), 'tag',l->>'tag',
        'speaker',left(l->>'speaker',160), 'actor',left(l->>'actor',160),
        'text',left(l->>'text',32768), 'source',pwq_search_source(l),
        'colours',jsonb_path_query_array(l,'$.notes[*].colour'))
$$;

CREATE OR REPLACE FUNCTION pwq_project_lines(lines jsonb)
RETURNS TABLE (ordinal bigint, entry jsonb) LANGUAGE sql IMMUTABLE AS $$
    SELECT n, pwq_project_line(l)
    FROM jsonb_array_elements(lines) WITH ORDINALITY AS row_data(l,n)
$$;

CREATE OR REPLACE FUNCTION pwq_sync_search() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    lines jsonb := CASE WHEN NOT NEW.deleted THEN NEW.body->'lines' END;
    previous_lines jsonb := CASE WHEN TG_OP='UPDATE' AND NOT OLD.deleted THEN OLD.body->'lines' END;
    previous_count integer := coalesce(jsonb_array_length(previous_lines),0);
    line_count integer := coalesce(jsonb_array_length(lines),0);
BEGIN
    IF line_count < previous_count THEN
        DELETE FROM transcript_search WHERE
            (workspace_id,campaign_id,session_id)=(NEW.workspace_id,NEW.campaign_id,NEW.id)
            AND ordinal > line_count;
    END IF;
    IF line_count = 0 THEN
        RETURN NEW;
    ELSIF previous_count = 0 THEN
        INSERT INTO transcript_search
            SELECT NEW.workspace_id,NEW.campaign_id,NEW.id,p.ordinal,p.entry
            FROM pwq_project_lines(lines) p;
        RETURN NEW;
    END IF;

    -- Zip by position, including appends (SQL NULL on the old side). Do
    -- not repeatedly detoast and index into either snapshot. Compare text
    -- because jsonb equality ignores decimal scale but ->> preserves it.
    WITH changed AS MATERIALIZED (
        SELECT n,pwq_project_line(line) AS entry
        FROM ROWS FROM (jsonb_array_elements(lines), jsonb_array_elements(previous_lines))
            WITH ORDINALITY AS diff(line,prior,n)
        WHERE line IS NOT NULL AND line::text COLLATE "C" IS DISTINCT FROM prior::text
    ), updated AS (
        UPDATE transcript_search t SET entry=c.entry
        FROM changed c
        WHERE (t.workspace_id,t.campaign_id,t.session_id,t.ordinal)=
            (NEW.workspace_id,NEW.campaign_id,NEW.id,c.n)
            AND c.n <= previous_count AND t.entry IS DISTINCT FROM c.entry
    )
    INSERT INTO transcript_search
        SELECT NEW.workspace_id,NEW.campaign_id,NEW.id,c.n,c.entry
        FROM changed c WHERE c.n > previous_count;
    RETURN NEW;
END
$$;
