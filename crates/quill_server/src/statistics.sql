-- Search projections omit timings and normalise sources. Use each current,
-- authorised session once, keeping full dialogue out of the aggregate.
WITH visible AS (
    SELECT s.id AS session_id, trim(entry->>'speaker') AS speaker,
           trim(entry->>'actor') AS actor,
           CASE WHEN jsonb_typeof(entry->'duration_ms')='number'
                THEN (entry->>'duration_ms')::numeric END AS duration_ms
    FROM sessions s
    LEFT JOIN campaign_access p ON (p.workspace_id,p.campaign_id,p.user_id)=($1,$2,$3)
    CROSS JOIN LATERAL jsonb_array_elements(s.body->'lines') AS lines(entry)
    WHERE s.workspace_id=$1 AND s.campaign_id=$2 AND NOT s.deleted
      AND coalesce(p.transcript,true) AND (p.sessions IS NULL OR s.id=ANY(p.sessions))
      AND lower(coalesce(entry->>'source','')) <> 'foundry' AND entry->>'foundry' IS NULL
), people AS (
    SELECT speaker AS name,count(*) AS lines,coalesce(sum(duration_ms),0) AS duration_ms
    FROM visible WHERE speaker<>'' GROUP BY speaker
    ORDER BY duration_ms DESC,speaker LIMIT 100
), cast_list AS (
    SELECT actor AS name,count(DISTINCT session_id) AS sessions
    FROM visible WHERE actor<>'' GROUP BY actor
    ORDER BY sessions DESC,actor LIMIT 100
)
SELECT jsonb_build_object(
    'sessions',(SELECT count(DISTINCT session_id) FROM visible),
    'speakers',coalesce((SELECT jsonb_agg(people ORDER BY duration_ms DESC,name) FROM people),'[]'::jsonb),
    'actors',coalesce((SELECT jsonb_agg(cast_list ORDER BY sessions DESC,name) FROM cast_list),'[]'::jsonb)
)
