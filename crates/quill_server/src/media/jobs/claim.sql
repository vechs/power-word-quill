-- Return the original prompt to one worker and clear the queue copy atomically.
-- Speech leases may recover from interrupted work, prompts require a fresh request.
WITH candidate AS (
    SELECT j.id, j.prompt FROM inference_jobs j
    JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(j.workspace_id,j.campaign_id,j.session_id)
    JOIN memberships m ON m.user_id=j.requester AND m.workspace_id=j.workspace_id
    LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(j.workspace_id,j.campaign_id,j.requester)
    WHERE j.workspace_id=$3 AND j.kind=ANY($4) AND s.version=j.version AND NOT s.deleted
        AND (j.not_before IS NULL OR j.not_before<=now())
        AND (j.compute IS NULL OR j.compute=$5)
        AND (NOT j.diarise OR ($5 IS NOT NULL AND 'diarisation'=ANY($6)))
        AND (($5::text IS NULL AND j.start_ms IS NULL AND j.model IS NULL) OR
             ($5 IS NOT NULL AND COALESCE(j.model,j.kind)=ANY($6)))
        AND (COALESCE(d.rejoined_as,m.role) IN ('owner','gm','editor') OR EXISTS (
            SELECT FROM campaign_owners o
            WHERE (o.workspace_id,o.campaign_id,o.user_id)=(j.workspace_id,j.campaign_id,j.requester)))
        AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
        AND (m.campaign_id IS NULL OR m.campaign_id=j.campaign_id OR d.rejoined_as IS NOT NULL)
        AND pwq_job_access(j.workspace_id,j.campaign_id,j.requester,j.session_id,j.track)
        AND (j.upload_id IS NULL OR EXISTS (SELECT FROM audio_tracks a WHERE a.upload_id=j.upload_id))
        AND (j.status='queued' OR (j.status='running' AND j.kind<>'llm' AND j.attempts<3 AND j.expires<now()))
    ORDER BY j.created_at LIMIT 1 FOR UPDATE OF j SKIP LOCKED
)
UPDATE inference_jobs j SET status='running',worker_id=$1,lease=$2,prompt=NULL,
    expires=clock_timestamp()+interval '2 minutes',attempts=attempts+1,
    started_at=clock_timestamp(),phase=CASE WHEN j.kind='llm' THEN 'generating' ELSE 'downloading' END
FROM candidate WHERE j.id=candidate.id
RETURNING j.id,j.kind,candidate.prompt,j.model,j.compute,j.start_ms,j.end_ms,j.diarise
