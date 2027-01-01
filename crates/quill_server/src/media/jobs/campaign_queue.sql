-- Only active work requested by this user in other visible sessions.
-- Use the partial jobs_ready index and never read prompt or result bodies.
SELECT jsonb_build_object(
    'session',j.session_id,
    'queued',count(*) FILTER (WHERE j.status='queued'),
    'running',count(*) FILTER (WHERE j.status='running')
)
FROM inference_jobs j
JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(j.workspace_id,j.campaign_id,j.session_id)
WHERE j.workspace_id=$1 AND j.campaign_id=$2 AND j.session_id<>$3 AND j.requester=$4
  AND j.status IN ('queued','running') AND NOT s.deleted
  AND pwq_job_access($1,$2,$4,j.session_id,j.track)
GROUP BY j.session_id
ORDER BY min(j.created_at),j.session_id
LIMIT 64
