-- Keep the searchable projection separate from recipients, private blocks,
-- discussion, file bytes and links to potentially hidden resources.
CREATE INDEX materials_search ON materials USING gin (
    to_tsvector('simple', coalesce(body->>'title','') || ' ' ||
        coalesce(body->>'text','') || ' ' || coalesce(body->>'tags',''))
);
