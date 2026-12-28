-- Campaign-scoped capability, bound to the issuing login. A new grant
-- replaces the prior one. No general API accepts its token.
CREATE TABLE wizard_keys (
 workspace_id uuid, campaign_id uuid, issuer uuid, device uuid NOT NULL REFERENCES devices ON DELETE CASCADE,
 digest bytea UNIQUE NOT NULL, context boolean NOT NULL, expires timestamptz NOT NULL,
 PRIMARY KEY(workspace_id,campaign_id,issuer),
 FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
 FOREIGN KEY(workspace_id,issuer) REFERENCES memberships ON DELETE CASCADE
);
-- Hosted deployments can narrow access without coupling the public
-- distribution to a billing schema. Checked at issuance and on every call.
CREATE FUNCTION pwq_wizard_mcp_allowed(account uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$ SELECT true $$;
CREATE FUNCTION pwq_drop_wizard_grants() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_TABLE_NAME='memberships' THEN
  DELETE FROM wizard_keys WHERE workspace_id=OLD.workspace_id AND issuer=OLD.user_id;
 ELSE
  DELETE FROM wizard_keys WHERE workspace_id=NEW.workspace_id AND issuer=NEW.user_id AND campaign_id=NEW.campaign_id;
 END IF;
 RETURN NULL;
END $$;
CREATE TRIGGER wizard_role_changed AFTER UPDATE OF role,campaign_id ON memberships
 FOR EACH ROW EXECUTE FUNCTION pwq_drop_wizard_grants();
CREATE TRIGGER wizard_campaign_changed AFTER INSERT OR UPDATE ON campaign_departures
 FOR EACH ROW EXECUTE FUNCTION pwq_drop_wizard_grants();
