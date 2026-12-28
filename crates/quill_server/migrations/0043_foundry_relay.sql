-- Per-campaign connection hints only. No player keys or GM secrets.
-- Retain a cleared revision so stale writers cannot recreate earlier presets.
CREATE TABLE campaign_relays (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    revision bigint NOT NULL CHECK (revision > 0),
    relay_url text NOT NULL,
    world text NOT NULL,
    shared boolean NOT NULL DEFAULT false,
    foundry_origin text NOT NULL DEFAULT '',
    payer uuid,
    PRIMARY KEY (workspace_id,campaign_id),
    FOREIGN KEY (workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
    CHECK ((payer IS NULL) = (foundry_origin = '')),
    CHECK ((relay_url = '') = (world = ''))
);
