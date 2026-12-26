-- One opt-in shared recording store per database. The UUID is an opaque
-- marker, not a credential. No endpoints or bucket names are persisted.
CREATE TABLE media_probe (
    singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
    marker uuid NOT NULL
);
