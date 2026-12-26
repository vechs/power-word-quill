-- The workspace owner is the original owner of each campaign. Transferring
-- one campaign never promotes its successor to workspace administrator.
CREATE TABLE campaign_owners (
    workspace_id uuid, campaign_id uuid, user_id uuid NOT NULL,
    PRIMARY KEY (workspace_id,campaign_id),
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships
);
CREATE TABLE campaign_departures (
    workspace_id uuid, campaign_id uuid, user_id uuid,
    -- An explicit campaign invitation can restore just this campaign at
    -- the new role. Never restore ownership from the workspace role.
    rejoined_as text CHECK (rejoined_as IN ('gm','editor','player','viewer')),
    PRIMARY KEY (workspace_id,user_id,campaign_id),
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE
);
-- Keep only opaque IDs to reject delayed publications and upload ID reuse.
CREATE TABLE deleted_campaigns (
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE, campaign_id uuid,
    PRIMARY KEY (workspace_id,campaign_id)
);
CREATE TABLE deleted_uploads (id uuid PRIMARY KEY);
-- The server commits these intents before touching filesystem or S3 data.
CREATE TABLE deleted_chunks (
    upload_id uuid REFERENCES deleted_uploads, start_byte bigint, digest text,
    PRIMARY KEY (upload_id,start_byte,digest)
);
