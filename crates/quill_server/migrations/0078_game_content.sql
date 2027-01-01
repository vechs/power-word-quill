-- Immutable publication notices survive catalogue rotation. Empty arrays
-- represent no tracked source. No claim of ownership for pre-migration data.
ALTER TABLE wizard_drafts ADD COLUMN game_sources jsonb NOT NULL DEFAULT '[]'
 CHECK (jsonb_typeof(game_sources)='array' AND jsonb_array_length(game_sources)<=32);
ALTER TABLE wizard_monsters ADD COLUMN game_sources jsonb NOT NULL DEFAULT '[]'
 CHECK (jsonb_typeof(game_sources)='array' AND jsonb_array_length(game_sources)<=32);

CREATE FUNCTION pwq_game_ai_allowed(sources jsonb) RETURNS boolean
 LANGUAGE sql IMMUTABLE STRICT AS $$
 SELECT NOT EXISTS (SELECT FROM jsonb_array_elements(sources) s WHERE s->'ai' IS DISTINCT FROM 'true'::jsonb)
$$;

-- Bind reviewed model context to its short-lived, revocable GM key.
ALTER TABLE wizard_keys ADD COLUMN game_sources jsonb NOT NULL DEFAULT '[]'
 CHECK (jsonb_typeof(game_sources)='array' AND jsonb_array_length(game_sources)<=32);
