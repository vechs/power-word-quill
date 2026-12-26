-- The optional mention is part of the retry identity, never a grant or
-- a public list of recipients. Notification rows store references only.
ALTER TABLE material_comments ADD COLUMN mention uuid;
CREATE TABLE material_watches (
    workspace_id uuid, campaign_id uuid, material_id uuid, user_id uuid,
    PRIMARY KEY (workspace_id,campaign_id,material_id,user_id),
    FOREIGN KEY (workspace_id,campaign_id,material_id) REFERENCES materials ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE
);
CREATE TABLE material_alerts (
    workspace_id uuid, campaign_id uuid, material_id uuid, user_id uuid, comment_id uuid,
    PRIMARY KEY (workspace_id,campaign_id,material_id,user_id,comment_id),
    FOREIGN KEY (workspace_id,campaign_id,material_id,comment_id) REFERENCES material_comments ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX alerts_by_comment ON material_alerts(workspace_id,campaign_id,material_id,comment_id);

-- The existing reset_material_discussion trigger clears comments, which
-- cascades to alerts. A new audience must opt into following again.
CREATE FUNCTION reset_material_watches() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM material_watches WHERE
        (workspace_id,campaign_id,material_id)=(OLD.workspace_id,OLD.campaign_id,OLD.id);
    RETURN NEW;
END;
$$;
CREATE TRIGGER reset_material_watches AFTER UPDATE OF visibility, recipients ON materials
FOR EACH ROW WHEN (
    OLD.visibility <> NEW.visibility OR NOT (
        OLD.recipients @> NEW.recipients AND NEW.recipients @> OLD.recipients
    )
) EXECUTE FUNCTION reset_material_watches();

CREATE FUNCTION expire_discussion_preferences() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM material_watches WHERE workspace_id=NEW.workspace_id AND user_id=NEW.user_id
        AND (TG_TABLE_NAME='memberships' OR campaign_id=NEW.campaign_id);
    DELETE FROM material_alerts WHERE workspace_id=NEW.workspace_id AND user_id=NEW.user_id
        AND (TG_TABLE_NAME='memberships' OR campaign_id=NEW.campaign_id);
    RETURN NEW;
END;
$$;
CREATE TRIGGER expire_member_preferences AFTER UPDATE OF role,campaign_id ON memberships
    FOR EACH ROW WHEN (OLD.role <> NEW.role OR OLD.campaign_id IS DISTINCT FROM NEW.campaign_id)
    EXECUTE FUNCTION expire_discussion_preferences();
CREATE TRIGGER expire_departed_preferences AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION expire_discussion_preferences();
