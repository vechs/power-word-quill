-- The reverse directions of the workspace and device catalogues are read
-- on every account refresh. Allow an operator to build them concurrently
-- before the normal transactional migration on a large installation.
CREATE INDEX IF NOT EXISTS memberships_by_user ON memberships (user_id, workspace_id);
CREATE INDEX IF NOT EXISTS devices_by_user ON devices (user_id, id);

-- A recording must belong to this exact track in this exact session. The
-- order also supports deletion by session, including retired uploads.
CREATE UNIQUE INDEX IF NOT EXISTS audio_uploads_scope ON audio_uploads
    (workspace_id, campaign_id, session_id, track, id);
CREATE INDEX IF NOT EXISTS audio_tracks_by_upload ON audio_tracks (upload_id);

-- IF NOT EXISTS alone also accepts an interrupted build or an unrelated
-- object with the same name. Refuse to record a successful migration then.
DO $$
DECLARE target record;
BEGIN
    FOR target IN SELECT * FROM (VALUES
        ('memberships_by_user', 'memberships', 'user_id, workspace_id', false),
        ('devices_by_user', 'devices', 'user_id, id', false),
        ('audio_uploads_scope', 'audio_uploads', 'workspace_id, campaign_id, session_id, track, id', true),
        ('audio_tracks_by_upload', 'audio_tracks', 'upload_id', false)
    ) AS candidates(idx, tbl, keys, must_unique)
    LOOP
        IF NOT EXISTS (
            SELECT FROM pg_index i JOIN pg_class c ON c.oid=i.indexrelid
                JOIN pg_am a ON a.oid=c.relam
            WHERE i.indexrelid=to_regclass(target.idx)
              AND i.indrelid=to_regclass(target.tbl)
              AND i.indisvalid AND i.indisready AND i.indisunique=target.must_unique AND i.indnkeyatts=i.indnatts
              AND a.amname='btree' AND i.indpred IS NULL AND i.indexprs IS NULL
              AND (SELECT string_agg(pg_get_indexdef(i.indexrelid, n, true), ', ' ORDER BY n)
                   FROM generate_series(1,i.indnatts) n) = target.keys
        ) THEN
            RAISE EXCEPTION 'Check the definition and validity of index % before migrating', target.idx;
        END IF;
    END LOOP;
END $$;

-- Preserve nullable scope and partial reaction uniqueness independently of
-- the stable row key used for replicated updates and deletes. UUIDs avoid
-- granting a runtime role new sequence privileges. The rolling, disposable
-- account_deliveries window is deliberately outside this durable set.
ALTER TABLE document_defaults ADD COLUMN row_key uuid DEFAULT gen_random_uuid() PRIMARY KEY;
ALTER TABLE review_budgets ADD COLUMN row_key uuid DEFAULT gen_random_uuid() PRIMARY KEY;
ALTER TABLE material_reactions ADD COLUMN row_key uuid DEFAULT gen_random_uuid() PRIMARY KEY;

-- A NULL scope and the all-zero workspace-only sentinel have different
-- authorisation meanings. Exempt both from campaign linkage without changing
-- the stored value or broadening membership on campaign deletion.
ALTER TABLE invitations ADD COLUMN campaign_ref uuid GENERATED ALWAYS AS
    (nullif(campaign_id, '00000000-0000-0000-0000-000000000000'::uuid)) STORED;
ALTER TABLE memberships ADD COLUMN campaign_ref uuid GENERATED ALWAYS AS
    (nullif(campaign_id, '00000000-0000-0000-0000-000000000000'::uuid)) STORED;

-- Require the explicit deletion workflow to clean up files, membership
-- exceptions and invitations first. Never cascade a direct campaign delete
-- through recording or grant records. Tombstones outlive their campaigns.
-- The original session publisher registers a campaign in an AFTER trigger.
ALTER TABLE sessions ADD CONSTRAINT sessions_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns
    DEFERRABLE INITIALLY DEFERRED NOT VALID;
ALTER TABLE materials ADD CONSTRAINT materials_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns NOT VALID;
ALTER TABLE campaign_emojis ADD CONSTRAINT campaign_emojis_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns NOT VALID;
ALTER TABLE campaign_access ADD CONSTRAINT campaign_access_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns NOT VALID;
ALTER TABLE campaign_owners ADD CONSTRAINT campaign_owners_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns NOT VALID;
ALTER TABLE campaign_departures ADD CONSTRAINT campaign_departures_campaign_fk
    FOREIGN KEY (workspace_id, campaign_id) REFERENCES campaigns NOT VALID;
ALTER TABLE memberships ADD CONSTRAINT memberships_campaign_fk
    FOREIGN KEY (workspace_id, campaign_ref) REFERENCES campaigns NOT VALID;
ALTER TABLE invitations ADD CONSTRAINT invitations_campaign_fk
    FOREIGN KEY (workspace_id, campaign_ref) REFERENCES campaigns NOT VALID;
ALTER TABLE audio_tracks ADD CONSTRAINT audio_tracks_upload_scope_fk
    FOREIGN KEY (workspace_id, campaign_id, session_id, track, upload_id)
    REFERENCES audio_uploads (workspace_id, campaign_id, session_id, track, id)
    ON DELETE CASCADE NOT VALID;

-- Validate before replacing the old upload-only FK or advancing the schema
-- marker. Refuse inconsistent data rather than inferring grants or deleting it.
ALTER TABLE sessions VALIDATE CONSTRAINT sessions_campaign_fk;
ALTER TABLE materials VALIDATE CONSTRAINT materials_campaign_fk;
ALTER TABLE campaign_emojis VALIDATE CONSTRAINT campaign_emojis_campaign_fk;
ALTER TABLE campaign_access VALIDATE CONSTRAINT campaign_access_campaign_fk;
ALTER TABLE campaign_owners VALIDATE CONSTRAINT campaign_owners_campaign_fk;
ALTER TABLE campaign_departures VALIDATE CONSTRAINT campaign_departures_campaign_fk;
ALTER TABLE memberships VALIDATE CONSTRAINT memberships_campaign_fk;
ALTER TABLE invitations VALIDATE CONSTRAINT invitations_campaign_fk;
ALTER TABLE audio_tracks VALIDATE CONSTRAINT audio_tracks_upload_scope_fk;
ALTER TABLE audio_tracks DROP CONSTRAINT audio_tracks_upload_id_fkey;
