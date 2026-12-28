-- Re-running an old speech job must never introduce diarisation.
ALTER TABLE inference_jobs ADD COLUMN diarise boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT speech_diarisation CHECK (NOT diarise OR kind IN ('whisper','rewhisper'));
