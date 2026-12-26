-- The transcript reader needs identifiers to load an individual result on
-- demand. Never materialise result text, segment bodies or unrelated prompts.
SELECT jsonb_build_object(
    'id',j.id,'kind',j.kind,'version',j.version,'track',j.track,
    'upload_id',j.upload_id,'status',j.status,'has_speech',true,
    'model',j.model,'start_ms',j.start_ms,'end_ms',j.end_ms,
    'started_ms',(extract(epoch FROM j.started_at)*1000)::bigint
)
FROM inference_jobs j
JOIN audio_tracks a USING(workspace_id,campaign_id,session_id,track,upload_id)
JOIN sessions s
    ON (s.workspace_id,s.campaign_id,s.id,s.version)=(j.workspace_id,j.campaign_id,j.session_id,j.version)
WHERE j.workspace_id=$1 AND j.campaign_id=$2 AND j.session_id=$3 AND j.requester=$4
    AND NOT s.deleted AND j.kind IN ('whisper','rewhisper') AND j.status='completed'
    AND j.speech IS NOT NULL AND pwq_job_access($1,$2,$4,$3,j.track)
ORDER BY j.created_at DESC,j.id DESC LIMIT 25
