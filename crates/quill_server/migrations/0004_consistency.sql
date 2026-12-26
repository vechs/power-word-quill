-- An unfinished upload from before this migration has no reliable base.
-- Keep its bytes for inspection rather than guessing which track it replaced.
ALTER TABLE audio_uploads ADD COLUMN base_upload uuid, ADD COLUMN retired boolean NOT NULL DEFAULT false;
UPDATE audio_uploads SET retired=true WHERE received<size;

-- Commit an intent before writing to either store. Publication removes the
-- intent in the very same transaction that inserts the chunk descriptor.
CREATE TABLE audio_staging (
    upload_id uuid NOT NULL REFERENCES audio_uploads(id),
    start_byte bigint NOT NULL,
    digest text NOT NULL,
    touched timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY(upload_id,start_byte,digest)
);
CREATE INDEX audio_staging_age ON audio_staging(touched);
CREATE INDEX unfinished_upload_age ON audio_uploads(updated_at) WHERE received<size AND NOT retired;
UPDATE inference_jobs j SET status='cancelled',lease=NULL,prompt=NULL
WHERE status IN ('queued','running') AND (
    NOT EXISTS (SELECT FROM sessions s WHERE s.workspace_id=j.workspace_id AND s.campaign_id=j.campaign_id
        AND s.id=j.session_id AND s.version=j.version AND NOT s.deleted)
    OR NOT EXISTS (SELECT FROM memberships m WHERE m.workspace_id=j.workspace_id AND m.user_id=j.requester
        AND (m.campaign_id IS NULL OR m.campaign_id=j.campaign_id) AND m.role IN ('editor','gm','owner'))
    OR (j.upload_id IS NOT NULL AND NOT EXISTS (SELECT FROM audio_tracks a WHERE a.upload_id=j.upload_id))
);
