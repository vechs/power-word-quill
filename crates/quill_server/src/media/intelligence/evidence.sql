-- The GIN projection supplies candidates only. Filter permissions and
-- classifications before ranking. Prefer passages containing every meaningful
-- term, retaining stemmed partial matches for aliases and earlier references.
WITH query AS (
    SELECT string_agg(q::text,' | ')::tsquery AS terms,
           string_agg(q::text,' & ')::tsquery AS all_terms
    FROM (SELECT DISTINCT plainto_tsquery('english',word) q FROM unnest($5::text[]) word) parsed
    WHERE numnode(q)>0
), scored AS (
    SELECT t.session_id, t.ordinal, s.version, s.updated, t.entry->>'id' AS line_id,
           pwq_evidence_vector(t.entry) @@ q.all_terms AS complete,
           ts_rank_cd(pwq_evidence_vector(t.entry),q.terms,32) AS relevance
    FROM transcript_search t JOIN sessions s
      ON (s.workspace_id,s.campaign_id,s.id)=(t.workspace_id,t.campaign_id,t.session_id)
    CROSS JOIN query q
    WHERE t.workspace_id=$1 AND t.campaign_id=$2 AND t.session_id<>$3
      AND NOT s.deleted AND s.summary->>'live'='false'
      AND coalesce(t.entry->>'tag','unclassified')=ANY($6::text[]) AND btrim(t.entry->>'text')<>''
      AND pwq_evidence_vector(t.entry) @@ q.terms
      AND pwq_job_access($1,$2,$4,t.session_id,NULL)
      -- A merged line in the current session is authoritative, even when
      -- the user has excluded its current classification.
      AND NOT EXISTS (
          SELECT FROM transcript_search active
          WHERE (active.workspace_id,active.campaign_id,active.session_id)=($1,$2,$3)
            AND active.entry->>'id'=t.entry->>'id')
), unique_lines AS (
    SELECT DISTINCT ON (line_id) * FROM scored
    ORDER BY line_id, updated DESC, session_id, ordinal
), ranked AS (
    SELECT *, row_number() OVER (PARTITION BY session_id ORDER BY complete DESC, relevance DESC, ordinal) AS position
    FROM unique_lines
), groups AS (
    -- Reserve bounded alternatives for non-speech events. Unpack at most
    -- 24 session bodies once each, regardless of the number of matches.
    SELECT session_id,version, array_agg(ordinal ORDER BY position) AS positions,
           bool_or(complete) AS full_match, max(relevance) AS best
    FROM ranked WHERE position<=96 GROUP BY session_id,version
    ORDER BY full_match DESC, best DESC, session_id LIMIT 24
), speech AS MATERIALIZED (
    SELECT g.session_id, g.version, lines.n,
           jsonb_build_object('id',lines.item->'id','utc_ms',lines.item->'utc_ms',
             'speaker',lines.item->'speaker','actor',lines.item->'actor',
             'text',lines.item->'text','tag',lines.item->'tag') AS item
    FROM groups g JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id,s.version)=($1,$2,g.session_id,g.version)
    CROSS JOIN LATERAL (
        SELECT n, item FROM jsonb_array_elements(s.body->'lines') WITH ORDINALITY AS data(item,n)
        WHERE n=ANY(g.positions) AND item->>'foundry' IS DISTINCT FROM 'true'
          AND item->>'source' IS DISTINCT FROM 'Foundry'
        ORDER BY array_position(g.positions,n) LIMIT 24
    ) lines
), selected AS (
    SELECT p.* FROM speech p JOIN ranked r ON (r.session_id,r.ordinal)=(p.session_id,p.n)
    ORDER BY r.complete DESC, r.relevance DESC, r.updated DESC, r.session_id, r.ordinal LIMIT 96
), batches AS (
    SELECT session_id,version,jsonb_agg(item ORDER BY n) AS lines
    FROM selected GROUP BY session_id,version
)
SELECT s.id,s.version,b.lines
FROM batches b JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id,s.version)=($1,$2,b.session_id,b.version)
ORDER BY s.updated,s.id FOR SHARE OF s
