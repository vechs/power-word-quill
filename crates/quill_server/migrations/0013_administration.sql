-- A campaign owner and a workspace administrator are separate grants.
CREATE UNIQUE INDEX one_workspace_owner ON memberships(workspace_id) WHERE role='owner';
CREATE TABLE workspace_audit (
    seq bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
    at timestamptz NOT NULL DEFAULT clock_timestamp(),
    actor uuid NOT NULL REFERENCES users,
    action text NOT NULL,
    subject uuid REFERENCES users,
    previous_role text,
    next_role text
);
CREATE INDEX workspace_audit_page ON workspace_audit(workspace_id, seq DESC);
