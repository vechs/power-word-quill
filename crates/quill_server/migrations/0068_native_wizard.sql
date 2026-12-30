-- At most one foreground lease per registered device. Deleting the parent
-- revokes it across replicas. Never put this digest in the devices table.
CREATE TABLE native_wizard_sessions (
    device uuid PRIMARY KEY REFERENCES devices(id) ON DELETE CASCADE,
    digest bytea NOT NULL UNIQUE CHECK (octet_length(digest) = 32),
    expires timestamptz NOT NULL
);
