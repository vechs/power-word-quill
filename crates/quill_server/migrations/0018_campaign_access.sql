-- Absent rows preserve pre-existing role defaults. Null means all, including
-- future sessions or track names. An empty array means none.
CREATE TABLE campaign_access (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    user_id uuid NOT NULL,
    revision uuid NOT NULL,
    sessions uuid[],
    tracks text[],
    transcript boolean NOT NULL,
    audio boolean NOT NULL,
    copy boolean NOT NULL,
    edit boolean NOT NULL,
    publish boolean NOT NULL,
    PRIMARY KEY (workspace_id,campaign_id,user_id),
    FOREIGN KEY (workspace_id,user_id) REFERENCES memberships ON DELETE CASCADE
);

-- Worker claims, input streams, retries, completions and history have no
-- browser credentials. Apply the same constraints to the original requester.
CREATE FUNCTION pwq_job_access(w uuid,c uuid,u uuid,s uuid,t text)
RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT NOT EXISTS (
    SELECT FROM campaign_access p
    WHERE (p.workspace_id,p.campaign_id,p.user_id)=(w,c,u)
      AND (NOT p.transcript OR NOT p.copy OR NOT p.edit
        OR (p.sessions IS NOT NULL AND NOT s=ANY(p.sessions))
        OR (t IS NOT NULL AND (NOT p.audio OR (p.tracks IS NOT NULL AND NOT t=ANY(p.tracks)))))
 )
$$;
