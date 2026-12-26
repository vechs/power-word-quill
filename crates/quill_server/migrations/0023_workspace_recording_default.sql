-- One installation policy shared by every regional replica. Existing spaces
-- keep their prior operator ceilings, including implicit unlimited storage.
CREATE TABLE recording_default (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    bytes bigint CHECK (bytes BETWEEN 0 AND 9007199254740991)
);
INSERT INTO recording_default(bytes) VALUES (NULL);
INSERT INTO recording_limits(workspace_id,operator_limit)
    SELECT id,NULL FROM workspaces ON CONFLICT (workspace_id) DO NOTHING;

-- Apply the policy server-side so runtime logins only need permission to
-- insert workspace_id. Resolve the table when this migration runs.
CREATE FUNCTION initial_recording_limit() RETURNS bigint
    LANGUAGE SQL STABLE RETURN (SELECT bytes FROM recording_default);
ALTER TABLE recording_limits ALTER COLUMN operator_limit SET DEFAULT initial_recording_limit();
