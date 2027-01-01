-- Reuse the existing metered worker queue. A run has exactly one kind of
-- evidence, so session history and approval endpoints cannot see wizard runs.
ALTER TABLE intelligence_runs
  ALTER COLUMN session_id DROP NOT NULL,
  ADD COLUMN wizard_entry uuid,
  ADD COLUMN wizard_action integer,
  ADD COLUMN wizard_require_plan boolean NOT NULL DEFAULT false,
  ADD FOREIGN KEY (workspace_id,campaign_id,wizard_entry)
    REFERENCES wizard_drafts(workspace_id,campaign_id,id) ON DELETE CASCADE,
  ADD CHECK ((session_id IS NOT NULL AND wizard_entry IS NULL AND wizard_action IS NULL)
    OR (session_id IS NULL AND wizard_entry IS NOT NULL AND wizard_action IS NOT NULL
        AND wizard_action BETWEEN 0 AND 15 AND anchors='{}' AND question='' AND tags='{}'
        AND location IN ('workspace','managed') AND total=1));
CREATE UNIQUE INDEX wizard_action_run ON intelligence_runs
  (workspace_id,campaign_id,wizard_entry,version,requester,wizard_action)
  WHERE wizard_entry IS NOT NULL AND status IN ('queued','running','completed');

-- Keep the existing transcript rules intact. Check GM, copy and edit rights
-- and the exact wizard revision again on worker claim, renewal and completion.
ALTER FUNCTION pwq_run_current(intelligence_runs) RENAME TO pwq_dialogue_current;
CREATE FUNCTION pwq_run_current(r intelligence_runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT CASE WHEN r.wizard_entry IS NULL THEN pwq_dialogue_current(r) ELSE EXISTS (
  SELECT FROM campaign_wizards w
  JOIN memberships m ON (m.workspace_id,m.user_id)=(w.workspace_id,r.requester)
  LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(w.workspace_id,w.campaign_id,r.requester)
  LEFT JOIN campaign_access a ON (a.workspace_id,a.campaign_id,a.user_id)=(w.workspace_id,w.campaign_id,r.requester)
  WHERE (w.workspace_id,w.campaign_id,w.revision,w.system)=(r.workspace_id,r.campaign_id,r.version,'pf2e')
  AND NOT EXISTS (SELECT FROM deleted_campaigns WHERE workspace_id=w.workspace_id AND campaign_id=w.campaign_id)
  AND m.guest_until IS NULL AND (m.campaign_id IS NULL OR m.campaign_id=w.campaign_id OR d.rejoined_as IS NOT NULL)
  AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
  AND (coalesce(d.rejoined_as,m.role)='gm' OR EXISTS (SELECT FROM campaign_owner_gms g
    WHERE (g.workspace_id,g.campaign_id,g.user_id)=(w.workspace_id,w.campaign_id,r.requester)))
  AND (a.user_id IS NULL OR (a.copy AND a.edit))
  AND public.pwq_wizard_allowed(coalesce(
     (SELECT user_id FROM campaign_owners WHERE workspace_id=w.workspace_id AND campaign_id=w.campaign_id),
     (SELECT user_id FROM memberships WHERE workspace_id=w.workspace_id AND role='owner')),r.wizard_require_plan)
 ) END
$$;

-- Discard the prompt and candidate as soon as any creation changes. The
-- immutable usage ledger remains settled for completed calls.
CREATE FUNCTION pwq_drop_action_runs() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 DELETE FROM intelligence_runs WHERE workspace_id=OLD.workspace_id AND campaign_id=OLD.campaign_id
   AND wizard_entry IS NOT NULL AND version<>NEW.revision;
 RETURN NULL;
END $$;
CREATE TRIGGER drop_action_runs AFTER UPDATE OF revision ON campaign_wizards
 FOR EACH ROW EXECUTE FUNCTION pwq_drop_action_runs();
