-- Independent of workspace membership. Keep no client-controlled labels,
-- addresses, credential identifiers or provider subjects in this log.
CREATE TABLE account_activity (
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT clock_timestamp(),
    action text NOT NULL CHECK(action IN (
        'Browser sign-in', 'App password sign-in', 'Account registered',
        'Created device token', 'Approved QR sign-in', 'QR sign-in',
        'Provider sign-in', 'Linked provider', 'Unlinked provider',
        'Signed out', 'Revoked device', 'Signed out other devices',
        'Changed password', 'Operator reset password'
    ))
);
CREATE INDEX account_activity_recent ON account_activity(user_id,seq DESC);
