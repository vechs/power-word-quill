-- One approval per delivery. No destination URL, message body or credential.
CREATE TABLE extension_deliveries (
    workspace_id uuid, campaign_id uuid, issuer uuid NOT NULL,
    id uuid, destination uuid NOT NULL,
    event text NOT NULL CHECK (event IN ('session_reminder','session_start','session_cancelled','recap_ready')),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    due timestamptz NOT NULL,
    status text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','cancelled','unconfirmed','delivered','expired')),
    PRIMARY KEY(workspace_id,campaign_id,id),
    FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
    FOREIGN KEY(workspace_id,issuer) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX extension_pending ON extension_deliveries(due) WHERE status='queued';
-- Demotion followed by reappointment must not revive old approvals.
CREATE FUNCTION pwq_cancel_extensions() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='memberships' THEN
        UPDATE extension_deliveries SET status='cancelled'
        WHERE workspace_id=OLD.workspace_id AND issuer=OLD.user_id AND status='queued';
    ELSE
        UPDATE extension_deliveries SET status='cancelled'
        WHERE workspace_id=NEW.workspace_id AND issuer=NEW.user_id AND campaign_id=NEW.campaign_id AND status='queued';
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER extension_role_changed AFTER UPDATE OF role,campaign_id ON memberships
 FOR EACH ROW EXECUTE FUNCTION pwq_cancel_extensions();
CREATE TRIGGER extension_campaign_changed AFTER INSERT OR UPDATE ON campaign_departures
 FOR EACH ROW EXECUTE FUNCTION pwq_cancel_extensions();
