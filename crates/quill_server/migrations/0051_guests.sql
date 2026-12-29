-- Invitation redemption and the ensuing read-only visit have separate clocks.
-- No library grant, ownership or role promotion can outlive the visit.
ALTER TABLE invitations ADD COLUMN guest_hours integer
    CHECK (guest_hours IS NULL OR (guest_hours IN (6,24,168) AND role='viewer'
      AND campaign_id IS NOT NULL AND campaign_id <> '00000000-0000-0000-0000-000000000000'));
ALTER TABLE memberships ADD COLUMN guest_until timestamptz
    CHECK (guest_until IS NULL OR (role='viewer' AND NOT library_access
      AND campaign_id IS NOT NULL AND campaign_id <> '00000000-0000-0000-0000-000000000000'));
