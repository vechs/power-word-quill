-- Resolve boundaries before pagination and text filtering. A chapter resets
-- the scene. A scene on the chapter's own line takes effect immediately.
WITH markers AS (
    SELECT a.session_id,x.ordinal,a.kind,a.title,
        lead(x.ordinal) OVER (PARTITION BY a.session_id,a.kind ORDER BY x.ordinal) AS next_kind,
        lead(x.ordinal) OVER (PARTITION BY a.session_id ORDER BY x.ordinal,a.kind='scene') AS next_any
    FROM session_annotations a JOIN transcript_search x
        ON (x.workspace_id,x.campaign_id,x.session_id,(x.entry->>'id')::uuid)=
            (a.workspace_id,a.campaign_id,a.session_id,a.line_id)
    LEFT JOIN campaign_access p ON (p.workspace_id,p.campaign_id,p.user_id)=(a.workspace_id,a.campaign_id,$3)
    WHERE a.workspace_id=$1 AND a.campaign_id=$2 AND a.kind IN ('chapter','scene')
        AND coalesce(p.transcript,true) AND (p.sessions IS NULL OR a.session_id=ANY(p.sessions))
        AND ($14::text IS NOT NULL OR $15::text IS NOT NULL)
), boundaries AS (
    SELECT session_id,ordinal,
        CASE WHEN kind='chapter' THEN next_kind ELSE next_any END AS stop,
        kind,title FROM markers
)
SELECT jsonb_build_object('session',t.session_id,'ordinal',t.ordinal,
    'line',entry->>'id','time',entry->>'time','speaker',entry->>'speaker',
    'text',left(entry->>'text',240))
FROM transcript_search t JOIN sessions s
    ON (s.workspace_id,s.campaign_id,s.id)=(t.workspace_id,t.campaign_id,t.session_id)
LEFT JOIN campaign_access p
    ON (p.workspace_id,p.campaign_id,p.user_id)=(t.workspace_id,t.campaign_id,$3)
WHERE t.workspace_id=$1 AND t.campaign_id=$2 AND NOT s.deleted
  AND coalesce(p.transcript,true) AND (p.sessions IS NULL OR t.session_id=ANY(p.sessions))
  AND (t.session_id,t.ordinal)>($4,$5)
  AND ($6='' OR to_tsvector('simple',entry->>'text') @@ websearch_to_tsquery('simple',$6))
  AND ($7::text IS NULL OR CASE WHEN 'speaker'=ANY($17::text[]) THEN lower(entry->>'speaker')<>lower($7)
      ELSE lower(entry->>'speaker')=lower($7) END)
  AND ($8::text IS NULL OR coalesce(lower(entry->>'actor')=lower($8),false)<>('actor'=ANY($17)))
  AND ($9::text IS NULL OR (lower(s.summary->>'name')=lower($9))<>('session'=ANY($17)))
  AND ($10::text IS NULL OR (entry->>'tag'=$10)<>('tag'=ANY($17)))
  AND ($11::int IS NULL OR (entry->'colours' @> jsonb_build_array($11::int))<>('colour'=ANY($17)))
  AND ($12::text IS NULL OR CASE $12 WHEN 'highlight' THEN jsonb_array_length(entry->'colours')>0
        WHEN 'tag' THEN entry->>'tag'<>'unclassified'
        WHEN 'actor' THEN coalesce(entry->>'actor','')<>'' END <> ('has'=ANY($17)))
  AND ($13::text IS NULL OR coalesce(entry->>'source'=$13,false)<>('source'=ANY($17)))
  AND ($14::text IS NULL OR EXISTS(
        SELECT FROM boundaries b WHERE b.session_id=t.session_id AND b.kind='chapter'
            AND t.ordinal>=b.ordinal AND (b.stop IS NULL OR t.ordinal<b.stop)
            AND lower(b.title)=lower($14))<>('chapter'=ANY($17)))
  AND ($15::text IS NULL OR EXISTS(
        SELECT FROM boundaries b WHERE b.session_id=t.session_id AND b.kind='scene'
            AND t.ordinal>=b.ordinal AND (b.stop IS NULL OR t.ordinal<b.stop)
            AND lower(b.title)=lower($15))<>('scene'=ANY($17)))
  AND (NOT $16::boolean OR EXISTS(
        SELECT FROM session_annotations a WHERE
            (a.workspace_id,a.campaign_id,a.session_id,a.line_id,a.kind)=
            (t.workspace_id,t.campaign_id,t.session_id,(entry->>'id')::uuid,'flag')
            AND NOT a.resolved)<>('is'=ANY($17)))
ORDER BY t.session_id,t.ordinal LIMIT 51
