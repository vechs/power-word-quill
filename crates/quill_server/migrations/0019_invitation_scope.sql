-- For campaign-scoped invitations, establish restrictions atomically at join.
ALTER TABLE invitations ADD COLUMN hold_sessions boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT hold_campaign_only CHECK (NOT hold_sessions OR campaign_id IS NOT NULL);
