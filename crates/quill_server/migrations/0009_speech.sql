-- Keep optional timing data tied to the job and its original upload.
ALTER TABLE inference_jobs ADD COLUMN speech jsonb
    CHECK (speech IS NULL OR (upload_id IS NOT NULL AND result IS NOT NULL
        AND kind IN ('whisper','rewhisper') AND status = 'completed'));
