-- A gated signup can use a link once without accepting membership.
ALTER TABLE invitations ADD COLUMN reserved_for uuid REFERENCES users(id) ON DELETE CASCADE;
-- A phone-approved web sign-in can answer an invite, but cannot manage devices.
ALTER TABLE desktop_requests ADD COLUMN browser boolean NOT NULL DEFAULT false;
ALTER TABLE devices ADD COLUMN browser_qr boolean NOT NULL DEFAULT false;
