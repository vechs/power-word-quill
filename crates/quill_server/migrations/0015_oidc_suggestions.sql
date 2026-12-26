-- An owner reviews a proposed role for an existing member. No raw group claims.
CREATE TABLE oidc_role_hints (
    workspace_id uuid, user_id uuid,
    provider text NOT NULL DEFAULT 'oidc' CHECK(provider='oidc'),
    id uuid NOT NULL UNIQUE,
    policy bytea NOT NULL,
    proposed text NOT NULL CHECK (proposed IN ('viewer','player','editor','gm')),
    expires timestamptz NOT NULL,
    PRIMARY KEY (workspace_id,user_id),
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE,
    FOREIGN KEY (user_id,provider) REFERENCES oauth_identities(user_id,provider) ON DELETE CASCADE
);
CREATE INDEX oidc_hint_expiry ON oidc_role_hints(expires);
