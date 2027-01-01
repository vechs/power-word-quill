-- Content-addressed immutable declarations. No customer or campaign identifiers.
CREATE TABLE game_notices (
    id text PRIMARY KEY,
    body text NOT NULL,
    CHECK (octet_length(body) BETWEEN 1 AND 131072),
    CHECK (id = encode(sha256(convert_to(body, 'UTF8')), 'hex'))
);
REVOKE ALL ON game_notices FROM PUBLIC;
DO $$ BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname='pwq_runtime') THEN
        REVOKE ALL ON game_notices FROM pwq_runtime;
        GRANT SELECT, INSERT ON game_notices TO pwq_runtime;
    END IF;
END $$;
