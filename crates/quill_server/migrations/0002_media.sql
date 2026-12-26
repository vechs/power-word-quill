-- Uploads are immutable once complete. A track only changes when a new
-- upload is committed, so readers never see a partially replaced recording.
CREATE TABLE audio_uploads (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    track text NOT NULL,
    uploader uuid NOT NULL REFERENCES users(id),
    content_type text NOT NULL,
    size bigint NOT NULL CHECK (size > 0),
    parts integer NOT NULL DEFAULT 0,
    received bigint NOT NULL DEFAULT 0 CHECK (received BETWEEN 0 AND size),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (workspace_id,campaign_id,session_id)
        REFERENCES sessions(workspace_id,campaign_id,id) ON DELETE CASCADE
);
CREATE TABLE audio_chunks (
    upload_id uuid NOT NULL REFERENCES audio_uploads(id) ON DELETE CASCADE,
    start_byte bigint NOT NULL,
    length bigint NOT NULL CHECK (length > 0),
    digest text NOT NULL,
    PRIMARY KEY (upload_id,start_byte)
);
CREATE TABLE audio_tracks (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    track text NOT NULL,
    upload_id uuid NOT NULL REFERENCES audio_uploads(id) ON DELETE CASCADE,
    PRIMARY KEY (workspace_id,campaign_id,session_id,track)
);

-- Tokens are independent of user logins and only authorise work on
-- explicitly submitted payloads in this workspace.
CREATE TABLE inference_workers (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    name text NOT NULL,
    capabilities text[] NOT NULL,
    token_hash bytea UNIQUE,
    last_seen timestamptz
);
CREATE TABLE inference_jobs (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    requester uuid NOT NULL REFERENCES users(id),
    kind text NOT NULL CHECK(kind IN ('whisper','rewhisper','llm')),
    version bigint NOT NULL,
    track text,
    upload_id uuid REFERENCES audio_uploads(id) ON DELETE CASCADE,
    prompt text,
    status text NOT NULL DEFAULT 'queued' CHECK(status IN ('queued','running','completed','failed','cancelled')),
    worker_id uuid REFERENCES inference_workers(id),
    lease uuid,
    expires timestamptz,
    attempts integer NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    result text,
    FOREIGN KEY (workspace_id,campaign_id,session_id)
        REFERENCES sessions(workspace_id,campaign_id,id) ON DELETE CASCADE
);
CREATE INDEX jobs_ready ON inference_jobs(workspace_id,created_at)
    WHERE status IN ('queued','running');
CREATE INDEX jobs_history ON inference_jobs(workspace_id,campaign_id,session_id,requester,created_at);
