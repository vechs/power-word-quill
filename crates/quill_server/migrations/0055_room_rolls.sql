-- A browser room is an independent recording. Its public rolls outlive the
-- invitation, just like microphone_clocks, without changing desktop revisions.
CREATE TABLE room_rolls (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    room uuid NOT NULL,
    opened_ms bigint NOT NULL,
    offset_ms integer NOT NULL CHECK (offset_ms BETWEEN 0 AND 86399999),
    ordinal bigint GENERATED ALWAYS AS IDENTITY,
    id uuid NOT NULL UNIQUE,
    fingerprint bytea NOT NULL CHECK (octet_length(fingerprint)=32),
    kind text NOT NULL,
    total integer NOT NULL,
    d20 smallint CHECK (d20 BETWEEN 1 AND 20),
    PRIMARY KEY (workspace_id,campaign_id,session_id,room,fingerprint),
    FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE
);
