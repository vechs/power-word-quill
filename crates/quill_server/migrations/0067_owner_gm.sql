-- Ownership and the GM role are independent. A workspace owner must opt in
-- separately in every campaign. Do not change membership or scoped invitations.
CREATE TABLE campaign_gm_grants (
    workspace_id uuid,
    user_id uuid,
    campaign_id uuid,
    granted_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (workspace_id,user_id,campaign_id),
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE
);
CREATE UNIQUE INDEX campaign_gm_owner ON campaign_gm_grants(workspace_id,campaign_id);
ALTER TABLE workspace_audit ADD COLUMN campaign_id uuid;

-- Recheck ownership while reading, even if a stale row exists after a restore.
CREATE VIEW campaign_owner_gms AS
SELECT g.workspace_id, g.user_id, g.campaign_id
FROM campaign_gm_grants g
JOIN memberships m USING (workspace_id,user_id)
LEFT JOIN campaign_owners o ON (o.workspace_id,o.campaign_id)=(g.workspace_id,g.campaign_id)
LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(g.workspace_id,g.campaign_id,g.user_id)
WHERE m.guest_until IS NULL
  AND (m.campaign_id IS NULL OR m.campaign_id=g.campaign_id OR d.rejoined_as IS NOT NULL)
  AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
  AND (o.user_id=g.user_id OR (o.user_id IS NULL AND m.role='owner' AND d.user_id IS NULL));

-- Transfers, departures and role changes invalidate the personal grant. A
-- later appointment must never restore a former issuer's key or public link.
CREATE FUNCTION pwq_revoke_owner_gm() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='memberships' THEN
        DELETE FROM campaign_gm_grants WHERE workspace_id=OLD.workspace_id AND user_id=OLD.user_id;
    ELSIF TG_TABLE_NAME='campaign_owners' THEN
        DELETE FROM campaign_gm_grants
            WHERE workspace_id=COALESCE(NEW.workspace_id,OLD.workspace_id)
              AND campaign_id=COALESCE(NEW.campaign_id,OLD.campaign_id);
    ELSE
        DELETE FROM campaign_gm_grants
            WHERE (workspace_id,user_id,campaign_id)=(NEW.workspace_id,NEW.user_id,NEW.campaign_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER revoke_owner_gm_role AFTER UPDATE OF role,campaign_id,guest_until ON memberships
    FOR EACH ROW EXECUTE FUNCTION pwq_revoke_owner_gm();
CREATE TRIGGER revoke_owner_gm_transfer AFTER INSERT OR UPDATE OR DELETE ON campaign_owners
    FOR EACH ROW EXECUTE FUNCTION pwq_revoke_owner_gm();
CREATE TRIGGER revoke_owner_gm_departure AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION pwq_revoke_owner_gm();

CREATE FUNCTION pwq_end_owner_gm() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM wizard_keys WHERE (workspace_id,campaign_id,issuer)=(OLD.workspace_id,OLD.campaign_id,OLD.user_id);
    DELETE FROM public_handouts WHERE (workspace_id,campaign_id,issuer)=(OLD.workspace_id,OLD.campaign_id,OLD.user_id);
    UPDATE extension_deliveries SET status='cancelled'
        WHERE (workspace_id,campaign_id,issuer)=(OLD.workspace_id,OLD.campaign_id,OLD.user_id) AND status='queued';
    RETURN NULL;
END $$;
CREATE TRIGGER owner_gm_ended AFTER DELETE ON campaign_gm_grants
    FOR EACH ROW EXECUTE FUNCTION pwq_end_owner_gm();
