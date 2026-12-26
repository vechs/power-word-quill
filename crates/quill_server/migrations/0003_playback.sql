CREATE TABLE streams (
    device uuid REFERENCES devices ON DELETE CASCADE,
    path text,
    digest bytea NOT NULL UNIQUE,
    expires timestamptz NOT NULL DEFAULT now() + interval '12 hours',
    PRIMARY KEY (device,path)
);
ALTER TABLE users ADD COLUMN login_start timestamptz NOT NULL DEFAULT now();
ALTER TABLE users ADD COLUMN attempts integer NOT NULL DEFAULT 0;
