-- Compact journal. Only the last invalidation per resource is needed, since
-- the client compares a full set of authorised identities at each catch-up.
-- A random stamp avoids sequence/transaction commit-order races.
CREATE TABLE replication_heads (
 workspace_id uuid, campaign_id uuid, kind text, id uuid,
 stamp uuid NOT NULL DEFAULT gen_random_uuid(),
 PRIMARY KEY(workspace_id,campaign_id,kind,id),
 FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE
);
CREATE TABLE campaign_resources (
 workspace_id uuid, campaign_id uuid, author uuid REFERENCES users ON DELETE CASCADE,
 kind text NOT NULL CHECK(kind IN ('roster','actors','chapters','references','foundry')),
 version bigint NOT NULL CHECK(version>0), body jsonb NOT NULL,
 operation uuid NOT NULL, changed_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(workspace_id,campaign_id,author,kind),
 FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE,
 CHECK(jsonb_typeof(body)='object' AND octet_length(body::text)<=16777216)
);
CREATE FUNCTION pwq_replication_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE w uuid; c uuid; k text:=TG_ARGV[0]; rid uuid;
BEGIN
 IF TG_OP='DELETE' THEN
  w:=OLD.workspace_id; c:=OLD.campaign_id;
  IF k='discussion' THEN rid:=OLD.material_id;
  ELSIF k='recording' THEN rid:=OLD.session_id;
  ELSE rid:=OLD.id; END IF;
 ELSE
  w:=NEW.workspace_id; c:=NEW.campaign_id;
  IF k='discussion' THEN rid:=NEW.material_id;
  ELSIF k='recording' THEN rid:=NEW.session_id;
  ELSE rid:=NEW.id; END IF;
 END IF;
 IF TG_OP='DELETE' AND k IN ('session','document') THEN
  DELETE FROM replication_heads WHERE workspace_id=w AND campaign_id=c AND id=rid
    AND kind IN (k,CASE WHEN k='session' THEN 'recording' ELSE 'discussion' END);
 ELSE
  INSERT INTO replication_heads(workspace_id,campaign_id,kind,id)
  SELECT w,c,k,rid WHERE EXISTS(SELECT FROM campaigns WHERE workspace_id=w AND id=c)
  ON CONFLICT(workspace_id,campaign_id,kind,id) DO UPDATE SET stamp=gen_random_uuid();
 END IF;
 RETURN NULL;
END $$;
-- Registration must run first for older clients publishing a new campaign.
CREATE TRIGGER zz_replica_session AFTER INSERT OR UPDATE OR DELETE ON sessions
 FOR EACH ROW EXECUTE FUNCTION pwq_replication_changed('session');
CREATE TRIGGER zz_replica_document AFTER INSERT OR UPDATE OR DELETE ON materials
 FOR EACH ROW EXECUTE FUNCTION pwq_replication_changed('document');
CREATE TRIGGER zz_replica_comment AFTER INSERT OR UPDATE OR DELETE ON material_comments
 FOR EACH ROW EXECUTE FUNCTION pwq_replication_changed('discussion');
CREATE TRIGGER zz_replica_reaction AFTER INSERT OR UPDATE OR DELETE ON material_reactions
 FOR EACH ROW EXECUTE FUNCTION pwq_replication_changed('discussion');
