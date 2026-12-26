CREATE TABLE users (
 id uuid PRIMARY KEY,
 username text NOT NULL UNIQUE,
 password_hash text NOT NULL
);
CREATE TABLE devices (
 id uuid PRIMARY KEY, user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
 digest bytea NOT NULL UNIQUE, label text NOT NULL, expires timestamptz NOT NULL,
 created timestamptz NOT NULL DEFAULT now(), is_login boolean NOT NULL
);
CREATE TABLE workspaces (id uuid PRIMARY KEY, name text NOT NULL);
CREATE TABLE memberships (
 workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
 user_id uuid REFERENCES users ON DELETE CASCADE,
 role text NOT NULL CHECK (role IN ('owner','gm','editor','player','viewer')),
 campaign_id uuid,
 CHECK (role <> 'owner' OR campaign_id IS NULL),
 PRIMARY KEY(workspace_id,user_id)
);
CREATE TABLE invitations (
 digest bytea PRIMARY KEY, workspace_id uuid NOT NULL REFERENCES workspaces ON DELETE CASCADE,
 role text NOT NULL CHECK (role IN ('gm','editor','player','viewer')),
 campaign_id uuid, expires timestamptz NOT NULL DEFAULT now()+interval '24 hours'
);
CREATE TABLE sessions (
 workspace_id uuid REFERENCES workspaces ON DELETE CASCADE, campaign_id uuid,
 id uuid, version bigint NOT NULL, body jsonb NOT NULL, deleted boolean NOT NULL DEFAULT false,
 updated timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY (workspace_id,campaign_id,id)
);
CREATE TABLE revisions (
 workspace_id uuid, campaign_id uuid, session_id uuid, version bigint, actor uuid NOT NULL REFERENCES users,
 operation_id uuid NOT NULL, request_hash bytea NOT NULL, body jsonb NOT NULL,
 created timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY (workspace_id,campaign_id,session_id,version),
 UNIQUE (workspace_id,campaign_id,session_id,actor,operation_id),
 FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE
);
-- Campaign materials have their own audience, independent of transcript roles.
CREATE TABLE materials (
 workspace_id uuid REFERENCES workspaces ON DELETE CASCADE, campaign_id uuid, id uuid,
 author uuid NOT NULL REFERENCES users, kind text NOT NULL CHECK(kind IN ('note','handout','knowledge')),
 visibility text NOT NULL CHECK(visibility IN ('private','campaign','selected','gm')),
 recipients uuid[] NOT NULL, body jsonb NOT NULL, version bigint NOT NULL,
 PRIMARY KEY (workspace_id,campaign_id,id)
);
ALTER TABLE sessions ADD COLUMN summary jsonb;
ALTER TABLE sessions ADD COLUMN refs jsonb;
