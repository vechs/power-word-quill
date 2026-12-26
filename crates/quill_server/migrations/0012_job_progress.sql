ALTER TABLE inference_jobs
    ADD COLUMN phase text CHECK (phase IN ('downloading','preparing','transcribing','generating')),
    ADD COLUMN started_at timestamptz,
    ADD COLUMN finished_at timestamptz;
