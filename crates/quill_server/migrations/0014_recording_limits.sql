-- Limits are shared by every replica. Missing rows mean unlimited.
CREATE TABLE recording_limits (
    workspace_id uuid PRIMARY KEY REFERENCES workspaces ON DELETE CASCADE,
    owner_limit bigint CHECK (owner_limit BETWEEN 0 AND 9007199254740991),
    operator_limit bigint CHECK (operator_limit BETWEEN 0 AND 9007199254740991)
);
CREATE INDEX audio_uploads_by_workspace ON audio_uploads(workspace_id);
-- A local operator command has no browser account.
ALTER TABLE workspace_audit ALTER COLUMN actor DROP NOT NULL;
