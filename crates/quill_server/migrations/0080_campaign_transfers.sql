-- A pending transfer lives in a workspace with no members. Its UUID never
-- leaves the server. The source tombstone rejects delayed sync writes.
CREATE TABLE campaign_transfers (
    id uuid PRIMARY KEY,
    workspace_id uuid NOT NULL REFERENCES workspaces,
    campaign_id uuid NOT NULL,
    staging uuid UNIQUE NOT NULL REFERENCES workspaces,
    sender uuid NOT NULL REFERENCES users,
    recipient uuid NOT NULL REFERENCES users,
    scoped uuid[] NOT NULL DEFAULT '{}',
    restore jsonb NOT NULL DEFAULT '{}',
    UNIQUE (workspace_id,campaign_id),
    -- Same-account moves stage and settle in one transaction.
    CHECK (workspace_id <> staging)
);
CREATE INDEX campaign_transfers_sender ON campaign_transfers(sender);
CREATE INDEX campaign_transfers_recipient ON campaign_transfers(recipient);

-- Completed private drafts have a foreign key to the original membership.
-- Keep each separately for rollback. No worker or recipient reads this table.
CREATE TABLE campaign_transfer_reviews (
    transfer uuid NOT NULL REFERENCES campaign_transfers ON DELETE CASCADE,
    workspace_id uuid NOT NULL,
    requester uuid NOT NULL,
    run jsonb NOT NULL,
    FOREIGN KEY (workspace_id,requester) REFERENCES memberships ON DELETE CASCADE
);
CREATE INDEX transfer_reviews_offer ON campaign_transfer_reviews(transfer);
CREATE INDEX transfer_reviews_requester ON campaign_transfer_reviews(workspace_id,requester);

-- The parent and its children change scope in one transaction. Keep the
-- existing referential actions and make only these checks deferrable.
DO $$
DECLARE fk record;
BEGIN
    FOR fk IN
        SELECT conrelid::regclass AS relation, conname
        FROM pg_constraint WHERE contype='f' AND NOT condeferrable
          AND conrelid IN (
            'inference_jobs'::regclass,'job_submissions'::regclass,
            'sessions'::regclass,'revisions'::regclass,'transcript_search'::regclass,
            'session_annotations'::regclass,'audio_uploads'::regclass,'audio_tracks'::regclass,
            'room_rolls'::regclass,'campaign_emojis'::regclass,'materials'::regclass,
            'material_comments'::regclass,'material_history'::regclass,'material_reactions'::regclass,
            'campaign_wizards'::regclass,'wizard_drafts'::regclass,'wizard_artwork'::regclass,
            'campaign_resources'::regclass,'private_speaker_bindings'::regclass,
            'campaign_owners'::regclass,'replication_heads'::regclass,'document_defaults'::regclass
          )
          AND confrelid IN ('campaigns'::regclass,'sessions'::regclass,'materials'::regclass,
            'material_comments'::regclass,'audio_uploads'::regclass,'campaign_wizards'::regclass,
            'wizard_drafts'::regclass,'campaign_resources'::regclass)
    LOOP
        EXECUTE format('ALTER TABLE %s ALTER CONSTRAINT %I DEFERRABLE INITIALLY IMMEDIATE',
                       fk.relation, fk.conname);
    END LOOP;
END $$;
