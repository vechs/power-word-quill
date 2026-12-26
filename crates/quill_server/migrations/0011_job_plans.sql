-- NULL means the original job contract (any registered worker, whole track).
ALTER TABLE inference_jobs
    ADD COLUMN model text CHECK (model IN ('small','medium','turbo','large')),
    ADD COLUMN compute text CHECK (compute IN ('cpu','gpu')),
    ADD COLUMN start_ms bigint,
    ADD COLUMN end_ms bigint,
    ADD COLUMN not_before timestamptz,
    ADD CONSTRAINT speech_window CHECK (
        (start_ms IS NULL AND end_ms IS NULL) OR
        (start_ms IS NOT NULL AND end_ms IS NOT NULL AND start_ms >= 0
         AND start_ms < end_ms AND end_ms <= 4294967295)),
    ADD CONSTRAINT speech_parameters CHECK (
        kind <> 'llm' OR (model IS NULL AND compute IS NULL AND start_ms IS NULL));
ALTER TABLE inference_workers
    ADD COLUMN compute text,
    ADD COLUMN models text[];
