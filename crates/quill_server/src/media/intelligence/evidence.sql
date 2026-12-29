-- Apply scope and classification before taking the best passages. Avoid
-- repeatedly unpacking full transcripts or retaining any inaccessible IDs.
WITH query AS (
    SELECT string_agg(q::text,' | ')::tsquery AS terms
    FROM (SELECT DISTINCT plainto_tsquery('english',word) q FROM unnest($5::text[]) word) parsed
    WHERE numnode(q)>0
), scored AS (
    SELECT t.session_id, t.ordinal, s.version, s.updated,
           ts_rank_cd(pwq_evidence_vector(t.entry),q.terms,32) AS relevance
    FROM transcript_search t JOIN sessions s
      ON (s.workspace_id,s.campaign_id,s.id)=(t.workspace_id,t.campaign_id,t.session_id)
    CROSS JOIN query q
    WHERE t.workspace_id=$1 AND t.campaign_id=$2 AND t.session_id<>$3
      AND NOT s.deleted AND s.summary->>'live'='false'
      AND t.entry->>'tag'=ANY($6::text[]) AND btrim(t.entry->>'text')<>''
      AND pwq_evidence_vector(t.entry) @@ q.terms
      AND pwq_job_access($1,$2,$4,t.session_id,NULL)
), ranked AS (
    SELECT *, row_number() OVER (PARTITION BY session_id ORDER BY relevance DESC, ordinal) AS position
    FROM scored
), selected AS (
    SELECT * FROM ranked WHERE position<=24
    ORDER BY relevance DESC, updated DESC, session_id, ordinal LIMIT 96
), groups AS (
    SELECT session_id,version,array_agg(ordinal ORDER BY ordinal) AS positions,
           max(relevance) AS best FROM selected GROUP BY session_id,version
    ORDER BY best DESC, session_id LIMIT 24
)
SELECT s.id,s.version,
       (SELECT jsonb_agg(item ORDER BY n)
        FROM jsonb_array_elements(s.body->'lines') WITH ORDINALITY AS lines(item,n)
        WHERE n=ANY(g.positions)) AS lines
FROM groups g JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id,s.version)=($1,$2,g.session_id,g.version)
ORDER BY s.updated,s.id FOR SHARE OF s
