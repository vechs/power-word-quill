-- Defaults are author scoped. An administrator cannot publish another
-- person's private writing by changing their own workspace defaults.
CREATE TABLE document_defaults (
    author uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
    campaign_id uuid,
    shared boolean NOT NULL,
    allow_clone boolean NOT NULL,
    CHECK (campaign_id IS NULL OR workspace_id IS NOT NULL),
    UNIQUE NULLS NOT DISTINCT(author, workspace_id, campaign_id),
    FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns(workspace_id,id) ON DELETE CASCADE
);
CREATE TABLE document_epochs (
    author uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
    version bigint NOT NULL DEFAULT 0
);
CREATE TABLE knowledge_pages (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    author uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
    title text NOT NULL, body text NOT NULL, category text NOT NULL,
    version bigint NOT NULL DEFAULT 1,
    inherit_access boolean NOT NULL DEFAULT true,
    shared boolean NOT NULL DEFAULT false,
    allow_clone boolean NOT NULL DEFAULT false,
    origin uuid, origin_version bigint,
    CHECK (workspace_id IS NOT NULL OR NOT shared)
);
CREATE INDEX knowledge_scope ON knowledge_pages(workspace_id,author);
CREATE UNIQUE INDEX knowledge_promotions ON knowledge_pages(workspace_id,origin) WHERE origin IS NOT NULL;
-- Existing audiences are deliberate local overrides.
ALTER TABLE materials ADD COLUMN inherit_access boolean NOT NULL DEFAULT false,
    ADD COLUMN allow_clone boolean NOT NULL DEFAULT false,
    ADD COLUMN origin uuid, ADD COLUMN origin_version bigint;
CREATE UNIQUE INDEX material_promotions ON materials(workspace_id,campaign_id,origin) WHERE origin IS NOT NULL;
CREATE INDEX material_inherited ON materials(author) WHERE inherit_access;
-- The closest explicit default wins as a unit. Account defaults never
-- expose the personal source page, only its promoted descendants.
CREATE FUNCTION document_policy(a uuid,w uuid,c uuid)
RETURNS TABLE(shared boolean,allow_clone boolean, inherited boolean)
LANGUAGE sql STABLE AS $$
    SELECT coalesce(d.shared,false),coalesce(d.allow_clone,false),
           w IS NOT NULL AND (d.workspace_id IS NULL OR d.campaign_id IS DISTINCT FROM c)
    FROM (VALUES(1)) anchor(x) LEFT JOIN LATERAL (
        SELECT * FROM document_defaults
        WHERE author=a AND (workspace_id=w OR workspace_id IS NULL)
        AND (campaign_id=c OR campaign_id IS NULL)
        ORDER BY campaign_id IS NOT NULL DESC, workspace_id IS NOT NULL DESC LIMIT 1
    ) d ON true
$$;

-- Once someone leaves, subsequent edits to personal defaults must not
-- republish anything they left behind. Freeze the last audience in place.
CREATE FUNCTION freeze_document_policy() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='memberships' THEN
        UPDATE knowledge_pages SET inherit_access=false,allow_clone=false,version=version+1
        WHERE workspace_id=OLD.workspace_id AND author=OLD.user_id AND (inherit_access OR allow_clone);
        UPDATE materials SET inherit_access=false,allow_clone=false,version=version+1
        WHERE workspace_id=OLD.workspace_id AND author=OLD.user_id AND (inherit_access OR allow_clone);
        RETURN OLD;
    END IF;
    IF NEW.rejoined_as IS NULL THEN
        UPDATE materials SET inherit_access=false,allow_clone=false,version=version+1
        WHERE workspace_id=NEW.workspace_id AND campaign_id=NEW.campaign_id
            AND author=NEW.user_id AND (inherit_access OR allow_clone);
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER freeze_member_documents AFTER DELETE ON memberships
    FOR EACH ROW EXECUTE FUNCTION freeze_document_policy();
CREATE TRIGGER freeze_campaign_documents AFTER INSERT OR UPDATE ON campaign_departures
    FOR EACH ROW EXECUTE FUNCTION freeze_document_policy();
