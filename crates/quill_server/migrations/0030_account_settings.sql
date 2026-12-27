-- Login identifiers and identity-provider associations remain independent.
CREATE TABLE account_settings (
    user_id uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    display_name text NOT NULL DEFAULT '' CHECK (octet_length(display_name) <= 120),
    default_visibility text NOT NULL DEFAULT 'private'
        CHECK (default_visibility IN ('private','selected','campaign','gm')),
    version bigint NOT NULL DEFAULT 0
);
-- Never include the contact address in member lists, login lookup or recovery.
ALTER TABLE users ADD COLUMN contact_email text;
