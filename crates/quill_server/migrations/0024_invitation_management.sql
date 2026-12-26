-- Public management IDs are random and independent of the single-use code
-- and its digest. Existing invitations retain their original lifetime.
ALTER TABLE invitations ADD COLUMN id uuid NOT NULL DEFAULT gen_random_uuid();
CREATE UNIQUE INDEX invitation_id ON invitations(id);
CREATE INDEX invitations_by_scope ON invitations(workspace_id,campaign_id,id);
