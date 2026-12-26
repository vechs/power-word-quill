-- Optional, anonymous to collaborators and ephemeral. One current review per
-- device, shared through the writer by all app replicas. Safe to lose on failover.
CREATE UNLOGGED TABLE review_presence (
    device uuid PRIMARY KEY REFERENCES devices ON DELETE CASCADE,
    participant uuid NOT NULL, workspace_id uuid NOT NULL, campaign_id uuid NOT NULL,
    material_id uuid NOT NULL, lease uuid NOT NULL, expires timestamptz NOT NULL,
    FOREIGN KEY (workspace_id,campaign_id,material_id) REFERENCES materials ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,participant) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX review_presence_material ON review_presence(workspace_id,campaign_id,material_id);
CREATE INDEX review_presence_expiry ON review_presence(expires);

CREATE FUNCTION clear_review_presence() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='materials' THEN
        DELETE FROM review_presence WHERE
            (workspace_id,campaign_id,material_id)=(NEW.workspace_id,NEW.campaign_id,NEW.id);
    ELSE
        DELETE FROM review_presence WHERE workspace_id=NEW.workspace_id AND participant=NEW.user_id
            AND (TG_TABLE_NAME='memberships' OR campaign_id=NEW.campaign_id);
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER clear_revision_presence AFTER UPDATE ON materials
    FOR EACH ROW EXECUTE FUNCTION clear_review_presence();
CREATE TRIGGER clear_member_presence AFTER UPDATE OF role,campaign_id ON memberships
    FOR EACH ROW EXECUTE FUNCTION clear_review_presence();
CREATE TRIGGER clear_departed_presence AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION clear_review_presence();
