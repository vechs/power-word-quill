-- A lost response must not schedule the same work on a second replica.
-- Reserve before enqueue in one transaction. Deletion clears the pointer
-- and keeps the operation spent. Never retain a prompt or a prompt digest.
CREATE TABLE job_submissions (
    workspace_id uuid NOT NULL,
    campaign_id uuid NOT NULL,
    session_id uuid NOT NULL,
    requester uuid NOT NULL,
    operation_id uuid NOT NULL,
    job_id uuid UNIQUE REFERENCES inference_jobs(id)
        ON DELETE SET NULL DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY (workspace_id, campaign_id, session_id, requester, operation_id),
    FOREIGN KEY (workspace_id, campaign_id, session_id)
        REFERENCES sessions(workspace_id, campaign_id, id) ON DELETE CASCADE
);
