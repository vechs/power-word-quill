-- Existing contact addresses have never been verified. Saving a new address
-- must revoke any previous proof and outstanding codes in the same transaction.
ALTER TABLE users ADD COLUMN email_verified boolean NOT NULL DEFAULT false;
CREATE TABLE account_codes (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    purpose text NOT NULL CHECK (purpose IN ('verify','reset')),
    digest bytea NOT NULL UNIQUE,
    expires timestamptz NOT NULL DEFAULT clock_timestamp() + interval '15 minutes',
    PRIMARY KEY (user_id,purpose)
);
-- Keep delivery attempts separate from challenges. Changing an address or
-- consuming a code must not reset mail quotas. No message contents or addresses.
CREATE TABLE account_deliveries (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    purpose text NOT NULL CHECK (purpose IN ('verify','reset')),
    sent_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE password_factors (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    sealed bytea NOT NULL,
    recovery bytea[] NOT NULL,
    pending_until timestamptz,
    last_step bigint NOT NULL DEFAULT -1
);
ALTER TABLE account_activity DROP CONSTRAINT account_activity_action_check;
ALTER TABLE account_activity ADD CONSTRAINT account_activity_action_check CHECK(action IN (
    'Browser sign-in', 'App password sign-in', 'Account registered',
    'Created device token', 'Approved QR sign-in', 'QR sign-in',
    'Provider sign-in', 'Linked provider', 'Unlinked provider',
    'Signed out', 'Revoked device', 'Signed out other devices',
    'Changed password', 'Operator reset password', 'Verified email',
    'Enabled password second factor', 'Disabled password second factor',
    'Used recovery code'
));
