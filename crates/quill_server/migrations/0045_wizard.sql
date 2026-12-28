-- Campaign-local drafts. A single revision covers ruleset choice, edits,
-- deletion, and proposals from other clients. Never store relay credentials.
CREATE TABLE campaign_wizards (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    system text NOT NULL CHECK (system ~ '^[a-z][a-z0-9_-]{0,31}$'),
    revision bigint NOT NULL CHECK (revision > 0),
    PRIMARY KEY (workspace_id,campaign_id),
    UNIQUE (workspace_id,campaign_id,system),
    FOREIGN KEY (workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE
);

CREATE TABLE wizard_drafts (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    id uuid NOT NULL,
    system text NOT NULL,
    draft jsonb NOT NULL,
    origin text NOT NULL CHECK (origin IN ('manual','mcp')),
    PRIMARY KEY (workspace_id,campaign_id,id),
    FOREIGN KEY (workspace_id,campaign_id,system)
        REFERENCES campaign_wizards(workspace_id,campaign_id,system) ON DELETE CASCADE,
    CHECK (jsonb_typeof(draft)='object' AND draft->'system' IS NOT DISTINCT FROM to_jsonb(system)
           AND octet_length(draft::text)<=32768)
);

-- Check the limit under the same parent lock for each writer, including
-- non-HTTP ingestion. The foreign key forbids switching systems under drafts.
CREATE FUNCTION pwq_wizard_capacity() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM 1 FROM campaign_wizards WHERE workspace_id=NEW.workspace_id AND campaign_id=NEW.campaign_id
      FOR NO KEY UPDATE;
    IF EXISTS (SELECT FROM wizard_drafts WHERE workspace_id=NEW.workspace_id AND campaign_id=NEW.campaign_id OFFSET 99) THEN
        RAISE EXCEPTION 'Wizard draft limit reached' USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER wizard_capacity BEFORE INSERT OR UPDATE OF workspace_id,campaign_id ON wizard_drafts
    FOR EACH ROW EXECUTE FUNCTION pwq_wizard_capacity();
