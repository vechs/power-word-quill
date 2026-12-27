-- Character names are private until the account elects to use them in a campaign.
-- Each assignment has an independent public ID to avoid cross-campaign correlation.
CREATE TABLE players (
    user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 120),
    PRIMARY KEY (user_id,id)
);
CREATE TABLE campaign_players (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    user_id uuid NOT NULL,
    player_id uuid NOT NULL,
    assignment uuid NOT NULL DEFAULT gen_random_uuid(),
    PRIMARY KEY (workspace_id,campaign_id,user_id,player_id),
    UNIQUE (workspace_id,campaign_id,assignment),
    FOREIGN KEY (workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE,
    FOREIGN KEY (user_id,player_id) REFERENCES players ON DELETE RESTRICT
);
CREATE INDEX player_assignments ON campaign_players(user_id, player_id);

-- A character in two campaigns may leave the first one and retain only
-- the second grant. This must not turn into workspace library membership.
ALTER TABLE memberships ADD COLUMN library_access boolean NOT NULL DEFAULT true;
UPDATE memberships SET library_access=false WHERE campaign_id IS NOT NULL;
