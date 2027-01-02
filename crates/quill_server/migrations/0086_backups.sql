-- Document snapshots stay account-bound even after a campaign is moved.
-- No credentials or S3 endpoints are persisted in PWQ.
CREATE SCHEMA pwq_backups;
REVOKE ALL ON SCHEMA pwq_backups FROM PUBLIC;
CREATE TABLE pwq_backups.activation(
  singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
  provider text NOT NULL REFERENCES pwq_plugins.installed
);
CREATE TABLE pwq_backups.objects(
  id uuid PRIMARY KEY, payer uuid NOT NULL REFERENCES public.users ON DELETE RESTRICT,
  workspace uuid NOT NULL, campaign uuid NOT NULL, kind text NOT NULL CHECK(kind IN ('backup','asset')),
  size bigint NOT NULL CHECK(size>0), digest text NOT NULL,
  created timestamptz NOT NULL DEFAULT now(), ready boolean NOT NULL DEFAULT false
);
CREATE INDEX object_usage ON pwq_backups.objects(payer);
CREATE INDEX backup_latest ON pwq_backups.objects(payer,workspace,campaign,created DESC) WHERE kind='backup';
CREATE INDEX backup_ready ON pwq_backups.objects(payer,created DESC) WHERE kind='backup' AND ready;
CREATE INDEX backup_pending ON pwq_backups.objects(created) WHERE kind='backup' AND NOT ready;

-- A private copy and a snapshot can each be removed independently.
CREATE TABLE pwq_backups.restore_receipts(
  snapshot uuid REFERENCES pwq_backups.objects(id) ON DELETE CASCADE,
  document uuid NOT NULL, workspace uuid NOT NULL, campaign uuid NOT NULL, restored uuid NOT NULL,
  PRIMARY KEY(snapshot,document),
  FOREIGN KEY(workspace,campaign,restored)
      REFERENCES public.materials(workspace_id,campaign_id,id) ON DELETE CASCADE
);
CREATE INDEX restored_material ON pwq_backups.restore_receipts(workspace,campaign,restored);
CREATE FUNCTION pwq_backups.drop_receipts() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
  DELETE FROM pwq_backups.restore_receipts WHERE (workspace,campaign)=(OLD.workspace_id,OLD.id);
  RETURN NEW;
END $$;
CREATE TRIGGER pwq_backup_move BEFORE UPDATE OF workspace_id,id ON public.campaigns
 FOR EACH ROW WHEN ((OLD.workspace_id,OLD.id) IS DISTINCT FROM (NEW.workspace_id,NEW.id))
 EXECUTE FUNCTION pwq_backups.drop_receipts();

-- Jobs can outlive a hidden reservation if a delayed PUT completes after a sweep.
CREATE TABLE pwq_backups.backup_retirements(
  id uuid PRIMARY KEY, payer uuid NOT NULL, generation uuid NOT NULL DEFAULT gen_random_uuid(),
  retry_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX backup_due ON pwq_backups.backup_retirements(retry_at,id);
CREATE TABLE pwq_backups.backup_work(
  author uuid, workspace_id uuid, campaign_id uuid,
  revision uuid NOT NULL DEFAULT gen_random_uuid(), lease uuid, until_at timestamptz,
  due timestamptz NOT NULL DEFAULT (now()+interval '23 hours'),
  PRIMARY KEY(author,workspace_id,campaign_id)
);
CREATE INDEX backup_work_due ON pwq_backups.backup_work(due,author,workspace_id,campaign_id);

-- Only one writer transaction can allocate an account's remaining bytes.
-- Offline conversion inserts existing objects as schema owner immediately
-- after activation, before the first allowance snapshot exists.
CREATE FUNCTION pwq_backups.meter() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
  IF TG_OP='DELETE' THEN
    PERFORM pwq_policy.charge(OLD.payer,0,-OLD.size);
  ELSE
    IF session_user=current_user AND current_setting('pwq.import_backups',true)='on' THEN
      UPDATE pwq_policy.accounts SET bytes=bytes+NEW.size
       WHERE id=NEW.payer AND snapshot IS NULL;
      IF FOUND THEN RETURN NULL; END IF;
    END IF;
    PERFORM pwq_policy.charge(NEW.payer,0,NEW.size);
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER snapshot_meter AFTER INSERT OR DELETE ON pwq_backups.objects
 FOR EACH ROW EXECUTE FUNCTION pwq_backups.meter();

CREATE FUNCTION pwq_backups.queue() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
  IF NOT EXISTS(SELECT FROM pwq_backups.activation) THEN RETURN NULL; END IF;
  IF TG_OP<>'INSERT' THEN
    INSERT INTO pwq_backups.backup_work(author,workspace_id,campaign_id)
      VALUES(OLD.author,OLD.workspace_id,OLD.campaign_id)
      ON CONFLICT(author,workspace_id,campaign_id) DO UPDATE SET revision=excluded.revision;
  END IF;
  IF TG_OP='INSERT' OR (TG_OP='UPDATE' AND
     (OLD.author,OLD.workspace_id,OLD.campaign_id) IS DISTINCT FROM
     (NEW.author,NEW.workspace_id,NEW.campaign_id)) THEN
    INSERT INTO pwq_backups.backup_work(author,workspace_id,campaign_id)
      VALUES(NEW.author,NEW.workspace_id,NEW.campaign_id)
      ON CONFLICT(author,workspace_id,campaign_id) DO UPDATE SET revision=excluded.revision;
  END IF;
  RETURN NULL;
END $$;
CREATE TRIGGER pwq_backup_dirty AFTER INSERT OR UPDATE OR DELETE ON public.materials
 FOR EACH ROW EXECUTE FUNCTION pwq_backups.queue();

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA pwq_backups FROM PUBLIC;
DO $$
BEGIN
  IF to_regrole('pwq_runtime') IS NOT NULL THEN
    GRANT USAGE ON SCHEMA pwq_backups TO pwq_runtime;
    GRANT SELECT,INSERT,DELETE,UPDATE(ready) ON pwq_backups.objects TO pwq_runtime;
    GRANT SELECT,INSERT ON pwq_backups.restore_receipts TO pwq_runtime;
    GRANT SELECT,INSERT,UPDATE,DELETE ON pwq_backups.activation,
      pwq_backups.backup_work,pwq_backups.backup_retirements TO pwq_runtime;
  END IF;
END $$;
