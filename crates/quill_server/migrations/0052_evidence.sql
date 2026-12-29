-- Reuse the existing permission-neutral projection. Names carry extra weight
-- when a question identifies a character or player. All ACLs are checked live.
CREATE FUNCTION pwq_evidence_vector(entry jsonb) RETURNS tsvector
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT setweight(to_tsvector('english',coalesce(entry->>'actor','')), 'A')
        || setweight(to_tsvector('english',coalesce(entry->>'speaker','')), 'B')
        || setweight(to_tsvector('english',coalesce(entry->>'text','')), 'C')
$$;
CREATE INDEX transcript_evidence ON transcript_search USING gin(pwq_evidence_vector(entry));
-- A citation can point outside the initiating session. Never persist a copy
-- of the cited text in the lookup map.
ALTER TABLE intelligence_runs ADD COLUMN source_sessions jsonb NOT NULL DEFAULT '{}';
