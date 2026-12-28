-- Estimate only from this requester's own comparable work for this session.
-- Avoid reading result bodies for timing or queue position calculations.
SELECT jsonb_build_object(
    'id',j.id,'kind',j.kind,'version',j.version,'track',j.track,
    'upload_id',j.upload_id,'status',j.status,
    'has_speech',j.speech IS NOT NULL,'diarise',j.diarise,'model',j.model,'compute',j.compute,
    'start_ms',j.start_ms,'end_ms',j.end_ms,'attempts',j.attempts,
    'phase',CASE WHEN j.status='running' THEN j.phase END,
    'not_before_ms',(extract(epoch FROM j.not_before)*1000)::bigint,
    'started_ms',(extract(epoch FROM j.started_at)*1000)::bigint,
    'earlier',CASE WHEN j.status='queued' THEN (
        SELECT count(*) FROM inference_jobs a
        WHERE a.workspace_id=$1 AND a.campaign_id=$2 AND a.session_id=$3 AND a.requester=$4 AND pwq_job_access($1,$2,$4,$3,a.track)
        AND a.status IN ('queued','running') AND a.created_at<j.created_at
        AND (a.not_before IS NULL OR a.not_before<=now())
    ) END,
    'estimate_seconds',CASE WHEN j.status IN ('queued','running') AND j.upload_id IS NOT NULL THEN (
        SELECT greatest(1,round(avg(seconds))) FROM (
            SELECT extract(epoch FROM (a.finished_at-a.started_at)) AS seconds
            FROM inference_jobs a
            WHERE a.workspace_id=$1 AND a.campaign_id=$2 AND a.session_id=$3 AND a.requester=$4 AND pwq_job_access($1,$2,$4,$3,a.track)
            AND a.diarise=j.diarise AND a.kind=j.kind AND a.upload_id=j.upload_id AND a.status='completed'
            AND a.finished_at>a.started_at
            AND a.model IS NOT DISTINCT FROM j.model AND a.compute IS NOT DISTINCT FROM j.compute
            AND (a.end_ms-a.start_ms) IS NOT DISTINCT FROM (j.end_ms-j.start_ms)
            ORDER BY a.created_at DESC LIMIT 8
        ) AS samples HAVING count(*)>0
    ) END
) || CASE
    WHEN NOT $5 THEN jsonb_build_object('result',j.result)
    WHEN j.status='running' AND j.expires<=now() THEN jsonb_build_object('queue_state','expired')
    WHEN j.status='running' THEN jsonb_build_object('check_after_ms',ceil(extract(epoch FROM j.expires-now())*1000))
    WHEN j.status='queued' AND j.not_before>now() THEN jsonb_build_object(
        'queue_state','scheduled','check_after_ms',ceil(extract(epoch FROM j.not_before-now())*1000))
    WHEN j.status='queued' AND greatest(j.created_at,j.not_before)+interval '2 minutes'<=now()
        THEN jsonb_build_object('queue_state','waiting')
    WHEN j.status='queued' THEN jsonb_build_object(
        'check_after_ms',ceil(extract(epoch FROM greatest(j.created_at,j.not_before)+interval '2 minutes'-now())*1000))
    ELSE '{}'::jsonb
END
FROM inference_jobs j
WHERE j.workspace_id=$1 AND j.campaign_id=$2 AND j.session_id=$3 AND j.requester=$4 AND pwq_job_access($1,$2,$4,$3,j.track)
ORDER BY j.created_at DESC,j.id DESC LIMIT 25
