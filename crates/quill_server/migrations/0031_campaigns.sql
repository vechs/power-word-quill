-- A campaign can outlive its last recording and can be prepared before
-- anyone starts recording. Keep UUIDs scoped to the publishing workspace.
CREATE TABLE campaigns (
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    id uuid NOT NULL CHECK (id <> '00000000-0000-0000-0000-000000000000'),
    name text NOT NULL,
    PRIMARY KEY (workspace_id,id)
);

-- Prefer the latest visible summary. A withdrawal scrubs the summary, so
-- use a neutral title for legacy campaigns with only withdrawn sessions.
INSERT INTO campaigns(workspace_id,id,name)
SELECT DISTINCT ON (workspace_id,campaign_id)
    workspace_id,campaign_id,coalesce(nullif(summary->>'campaign',''),'Campaign')
FROM sessions
WHERE campaign_id <> '00000000-0000-0000-0000-000000000000'
ORDER BY workspace_id,campaign_id,deleted,updated DESC,id;

-- Old writers only insert sessions. Register their campaigns atomically too,
-- without letting an uploaded snapshot rename an existing campaign.
CREATE FUNCTION pwq_register_campaign() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO campaigns(workspace_id,id,name)
        VALUES(NEW.workspace_id,NEW.campaign_id,coalesce(nullif(NEW.summary->>'campaign',''),'Campaign'))
        ON CONFLICT (workspace_id,id) DO NOTHING;
    RETURN NEW;
END
$$;
CREATE TRIGGER register_campaign AFTER INSERT ON sessions
    FOR EACH ROW EXECUTE FUNCTION pwq_register_campaign();
