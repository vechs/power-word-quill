-- Marker revisions are independent of transcript revisions. Resolve their
-- current line offsets at read time instead of rewriting rows on each edit.
CREATE INDEX transcript_line_identity ON transcript_search
    (workspace_id,campaign_id,session_id,((entry->>'id')::uuid));

CREATE FUNCTION pwq_search_source(line jsonb) RETURNS text LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE
        WHEN line->>'foundry'='true' THEN NULL
        WHEN line->>'source' IN ('Microphone','microphone') THEN 'microphone'
        WHEN line->>'source' IN ('Discord','speaker') THEN 'speaker'
    END
$$;

CREATE OR REPLACE FUNCTION pwq_project_lines(lines jsonb)
RETURNS TABLE (ordinal bigint, entry jsonb) LANGUAGE sql IMMUTABLE AS $$
    SELECT n, jsonb_build_object(
        'id',l->>'id', 'time',left(l->>'time',64), 'tag',l->>'tag',
        'speaker',left(l->>'speaker',160), 'actor',left(l->>'actor',160),
        'text',left(l->>'text',32768), 'source',pwq_search_source(l),
        'colours',jsonb_path_query_array(l,'$.notes[*].colour'))
    FROM jsonb_array_elements(lines) WITH ORDINALITY AS row_data(l,n)
$$;

UPDATE transcript_search t SET entry=t.entry || jsonb_build_object('source',pwq_search_source(l))
FROM sessions s CROSS JOIN LATERAL jsonb_array_elements(s.body->'lines') WITH ORDINALITY AS data(l,n)
WHERE (s.workspace_id,s.campaign_id,s.id,n)=(t.workspace_id,t.campaign_id,t.session_id,t.ordinal)
    AND NOT s.deleted;
