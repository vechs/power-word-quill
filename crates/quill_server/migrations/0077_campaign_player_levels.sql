-- A character can level independently in each campaign. A missing level means
-- untracked, not level one.
ALTER TABLE campaign_players
    ADD COLUMN level integer CHECK (level BETWEEN 1 AND 20);
