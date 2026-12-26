-- One invitation at a time. An identifier is never a bearer credential.
CREATE TABLE microphone_rooms (
    workspace_id uuid, campaign_id uuid, session_id uuid,
    id uuid NOT NULL UNIQUE,
    opened timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (workspace_id,campaign_id,session_id),
    FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE
);
CREATE TABLE microphone_takes (
    id uuid PRIMARY KEY,
    room uuid NOT NULL REFERENCES microphone_rooms(id) ON DELETE CASCADE,
    participant uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    track text NOT NULL UNIQUE,
    consented timestamptz NOT NULL DEFAULT clock_timestamp(),
    heartbeat timestamptz NOT NULL DEFAULT clock_timestamp(),
    approved boolean NOT NULL DEFAULT false,
    stopped boolean NOT NULL DEFAULT false,
    draft_key bytea CHECK(draft_key IS NULL OR octet_length(draft_key)=32),
    UNIQUE (room, participant)
);
