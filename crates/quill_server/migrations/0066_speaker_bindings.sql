-- A transactional projection of a single reviewed identity revision. This
-- roster is deliberately independent of the optional general roster upload.
-- Keep provider digits as text. Never build a cross-campaign lookup.
CREATE TABLE private_speaker_bindings (
 workspace_id uuid, campaign_id uuid, author uuid,
 resource text NOT NULL DEFAULT 'identities' CHECK(resource='identities'),
 revision bigint NOT NULL CHECK(revision>0),
 speaker uuid CHECK(speaker<>'00000000-0000-0000-0000-000000000000'),
 slot smallint CHECK(slot BETWEEN 0 AND 16),
 kind text NOT NULL CHECK(kind IN ('name','alias','discord_id')),
 label text NOT NULL CHECK(btrim(label)<>'' AND octet_length(label)<=640),
 CHECK((slot=0)=(kind='name')),
 CHECK(kind<>'discord_id' OR label ~ '^[1-9][0-9]{14,19}$'),
 PRIMARY KEY(workspace_id,campaign_id,author,speaker,slot),
 FOREIGN KEY(workspace_id,campaign_id,author,resource)
    REFERENCES campaign_resources ON DELETE CASCADE
);
-- Rust also checks Unicode collisions before writing. Keep numeric display
-- names in the alias namespace even when the same digits are an account ID.
CREATE UNIQUE INDEX private_binding_unique ON private_speaker_bindings
 (workspace_id,campaign_id,author,(kind='discord_id'),lower(btrim(label) COLLATE "C"));

CREATE FUNCTION pwq_speaker_rows(payload jsonb)
 RETURNS TABLE(speaker uuid,slot smallint,kind text,label text)
 LANGUAGE sql IMMUTABLE AS $$
 SELECT key::uuid,0::smallint,'name',value->>'name' FROM jsonb_each(payload)
 UNION ALL
 SELECT s.key::uuid,b.pos::smallint,b.item->>'kind',b.item->>'value'
 FROM jsonb_each(payload) s,
      LATERAL jsonb_array_elements(s.value->'bindings') WITH ORDINALITY AS b(item,pos)
$$;

INSERT INTO private_speaker_bindings
 (workspace_id,campaign_id,author,revision,speaker,slot,kind,label)
 SELECT r.workspace_id,r.campaign_id,r.author,r.version,b.*
 FROM (SELECT * FROM campaign_resources WHERE kind='identities') r,
      LATERAL pwq_speaker_rows(r.body) b;

CREATE FUNCTION pwq_update_bindings() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='UPDATE' AND OLD.version=NEW.version AND OLD.body=NEW.body THEN RETURN NULL; END IF;
 DELETE FROM private_speaker_bindings WHERE (workspace_id,campaign_id,author)
      = (NEW.workspace_id,NEW.campaign_id,NEW.author);
 INSERT INTO private_speaker_bindings
   (workspace_id,campaign_id,author,revision,speaker,slot,kind,label)
 SELECT NEW.workspace_id,NEW.campaign_id,NEW.author,NEW.version,b.*
 FROM pwq_speaker_rows(NEW.body) b;
 RETURN NULL;
END
$$;
CREATE TRIGGER speaker_bindings AFTER INSERT OR UPDATE ON campaign_resources
 FOR EACH ROW WHEN (NEW.kind='identities') EXECUTE FUNCTION pwq_update_bindings();
