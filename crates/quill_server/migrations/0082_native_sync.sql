-- Earlier native sessions and manually created tokens share the same
-- representation. Never grant access by guessing from a device label.
-- Existing full web logins retain their separate is_login permission.
ALTER TABLE devices ADD COLUMN native_sync boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT native_sync_not_browser
    CHECK (NOT native_sync OR (NOT is_login AND NOT browser_qr));
