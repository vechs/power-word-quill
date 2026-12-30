-- Per-member interface preferences. Never grant visibility to the GM or a successor.
CREATE TABLE campaign_preferences (
 workspace_id uuid, campaign_id uuid, author uuid, kind text CHECK(kind IN ('views','searches','vocabulary')),
 version bigint NOT NULL CHECK(version>0), operation uuid NOT NULL,
 body jsonb NOT NULL CHECK(jsonb_typeof(body)='object' AND octet_length(body::text)<=524288),
 PRIMARY KEY(workspace_id,campaign_id,author,kind),
 FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
 FOREIGN KEY(workspace_id,author) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX preference_member ON campaign_preferences(workspace_id,author);

-- Only a single filter with identical semantics on both engines can enter
-- the browser's executable list. Keep other expressions opaque to the web.
CREATE FUNCTION pwq_common_search(q text) RETURNS boolean LANGUAGE sql IMMUTABLE AS $$
 SELECT q ~ '^(source:(microphone|speaker)|tag:(ic|ooc|narration|rules|table|unclassified)|has:(tag|actor|highlight)|is:flagged)$'
$$;
INSERT INTO campaign_preferences(workspace_id,campaign_id,author,kind,version,operation,body)
SELECT workspace_id,campaign_id,user_id,'searches',1,gen_random_uuid(),jsonb_object_agg(query,true)
FROM saved_searches WHERE pwq_common_search(query) GROUP BY workspace_id,campaign_id,user_id;
