-- Store only the two plain fields under review. No hidden blocks,
-- recipients, images, citations or relation identifiers in these snapshots.
CREATE TABLE material_history (
    workspace_id uuid, campaign_id uuid, material_id uuid,
    version bigint, title text NOT NULL, body text NOT NULL,
    changed_at timestamptz, proposed_by uuid REFERENCES users, restored_from bigint,
    PRIMARY KEY (workspace_id,campaign_id,material_id,version),
    FOREIGN KEY (workspace_id,campaign_id,material_id) REFERENCES materials ON DELETE CASCADE
);
CREATE TABLE material_proposals (
    workspace_id uuid, campaign_id uuid, material_id uuid,
    id uuid PRIMARY KEY, proposer uuid NOT NULL REFERENCES users, base bigint NOT NULL,
    title text, body text, submitted timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (workspace_id,campaign_id,material_id,proposer),
    FOREIGN KEY (workspace_id,campaign_id,material_id) REFERENCES materials ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,proposer) REFERENCES memberships ON DELETE CASCADE
);
CREATE FUNCTION record_material_text() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        DELETE FROM material_proposals WHERE
            (workspace_id,campaign_id,material_id)=(OLD.workspace_id,OLD.campaign_id,OLD.id);
        IF NEW.body->>'title'=OLD.body->>'title' AND NEW.body->>'text'=OLD.body->>'text' THEN
            RETURN NEW;
        END IF;
    END IF;
    INSERT INTO material_history(workspace_id,campaign_id,material_id,version,title,body,changed_at)
    VALUES (NEW.workspace_id,NEW.campaign_id,NEW.id,NEW.version,NEW.body->>'title',NEW.body->>'text',NEW.changed_at);
    RETURN NEW;
END;
$$;
CREATE TRIGGER record_material_text AFTER INSERT OR UPDATE ON materials
    FOR EACH ROW EXECUTE FUNCTION record_material_text();
INSERT INTO material_history(workspace_id,campaign_id,material_id,version,title,body,changed_at)
SELECT workspace_id,campaign_id,id,version,body->>'title',body->>'text',changed_at FROM materials;

-- Drop pending contributions on scope or role changes, even if access is later restored.
CREATE FUNCTION expire_material_proposals() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM material_proposals WHERE workspace_id=NEW.workspace_id AND proposer=NEW.user_id
       AND (TG_TABLE_NAME='memberships' OR campaign_id=NEW.campaign_id);
    RETURN NEW;
END;
$$;
CREATE TRIGGER expire_member_proposals AFTER UPDATE OF role,campaign_id ON memberships
    FOR EACH ROW EXECUTE FUNCTION expire_material_proposals();
CREATE TRIGGER expire_departed_proposals AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION expire_material_proposals();
