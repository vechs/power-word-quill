-- Mirror claim.sql. Keep device, task, model and diarisation together.
-- Legacy workers can accept only an untimed request with default settings.
SELECT DISTINCT jsonb_build_object(
    'kind',task,
    'compute',w.compute,
    'model',CASE WHEN w.compute IS NULL OR model=task THEN 'default' ELSE model END,
    'diarise',w.compute IS NOT NULL AND task<>'llm' AND 'diarisation'=ANY(w.models)
) AS offer
FROM inference_workers w
CROSS JOIN LATERAL unnest(w.capabilities) AS caps(task)
CROSS JOIN LATERAL unnest(CASE WHEN w.compute IS NULL THEN ARRAY[task] ELSE w.models END) AS options(model)
WHERE w.workspace_id=$1 AND w.token_hash IS NOT NULL
    AND w.last_seen >= now() - interval '2 minutes'
    AND (model=task OR (task IN ('whisper','rewhisper') AND model IN ('small','medium','turbo','large')))
ORDER BY offer
