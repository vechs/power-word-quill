-- One revocable capability per handout. Never duplicate the handout or store
-- the bearer code. A separate random management ID protects against stale
-- revocations after a link has expired and been replaced.
CREATE TABLE public_handouts (
    workspace_id uuid,
    campaign_id uuid,
    material_id uuid,
    issuer uuid NOT NULL,
    version bigint NOT NULL CHECK(version>0),
    id uuid NOT NULL UNIQUE,
    digest bytea NOT NULL UNIQUE CHECK(octet_length(digest)=32),
    expires timestamptz NOT NULL,
    PRIMARY KEY (workspace_id,campaign_id,material_id),
    FOREIGN KEY (workspace_id,campaign_id,material_id) REFERENCES materials ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,issuer) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX public_handout_issuer ON public_handouts(workspace_id,issuer,campaign_id);

-- Rejoining a campaign or regaining a role must not revive a prior link.
CREATE FUNCTION pwq_drop_public_handouts() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='materials' THEN
        DELETE FROM public_handouts WHERE (workspace_id,campaign_id,material_id)=
            (OLD.workspace_id,OLD.campaign_id,OLD.id);
    ELSIF TG_TABLE_NAME='memberships' THEN
        DELETE FROM public_handouts WHERE workspace_id=OLD.workspace_id AND issuer=OLD.user_id;
    ELSE
        DELETE FROM public_handouts WHERE (workspace_id,campaign_id,issuer)=
            (NEW.workspace_id,NEW.campaign_id,NEW.user_id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER public_handout_edited AFTER UPDATE OF version,author,visibility,kind,allow_clone ON materials
    FOR EACH ROW EXECUTE FUNCTION pwq_drop_public_handouts();
CREATE TRIGGER public_handout_role AFTER UPDATE OF role,campaign_id ON memberships
    FOR EACH ROW EXECUTE FUNCTION pwq_drop_public_handouts();
CREATE TRIGGER public_handout_departure AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION pwq_drop_public_handouts();
CREATE TRIGGER public_handout_access AFTER INSERT OR UPDATE ON campaign_access
    FOR EACH ROW WHEN (NOT NEW.copy) EXECUTE FUNCTION pwq_drop_public_handouts();
