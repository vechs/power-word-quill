-- Shared by a user's memberships. Older profile clients omit this field on writes.
ALTER TABLE account_settings ADD COLUMN preferences jsonb NOT NULL DEFAULT '{}'
    CHECK (jsonb_typeof(preferences) = 'object' AND octet_length(preferences::text) <= 4096);
