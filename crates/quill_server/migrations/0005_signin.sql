-- QR grants inherit the approving device's lifetime and revocation.
ALTER TABLE devices ADD COLUMN approved_by uuid REFERENCES devices(id) ON DELETE CASCADE;
CREATE INDEX devices_parent ON devices(approved_by) WHERE approved_by IS NOT NULL;
CREATE TABLE desktop_requests (
    id uuid PRIMARY KEY,
    challenge text NOT NULL UNIQUE,
    approver uuid REFERENCES devices(id) ON DELETE CASCADE,
    expires timestamptz NOT NULL DEFAULT now()+interval '2 minutes'
);
CREATE INDEX desktop_expiry ON desktop_requests(expires);

-- A provider's immutable subject must be linked from an existing web login.
CREATE TABLE oauth_identities (
    provider text,
    subject text,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY(provider,subject),
    UNIQUE(user_id,provider)
);
CREATE TABLE oauth_requests (
    state bytea PRIMARY KEY,
    browser bytea NOT NULL,
    provider text NOT NULL,
    verifier text NOT NULL,
    linking uuid REFERENCES devices(id) ON DELETE CASCADE,
    native jsonb,
    expires timestamptz NOT NULL DEFAULT now()+interval '5 minutes',
    CHECK ((linking IS NULL) <> (native IS NULL))
);
CREATE INDEX oauth_expiry ON oauth_requests(expires);
CREATE TABLE oauth_grants (
    code bytea PRIMARY KEY,
    challenge text NOT NULL,
    platform text NOT NULL,
    provider text NOT NULL,
    subject text NOT NULL,
    user_id uuid NOT NULL,
    expires timestamptz NOT NULL DEFAULT now()+interval '60 seconds',
    FOREIGN KEY (provider,subject) REFERENCES oauth_identities ON DELETE CASCADE
);
CREATE INDEX grant_expiry ON oauth_grants(expires);
