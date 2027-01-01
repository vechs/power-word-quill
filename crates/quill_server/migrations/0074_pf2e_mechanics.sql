-- These checks had PostgreSQL-generated names. Resolve the exact checks
-- inside our schema rather than relying on a suffix assigned during install.
DO $$
DECLARE action_check name;
        draft_check name;
BEGIN
    SELECT conname INTO STRICT action_check FROM pg_constraint
      WHERE conrelid='intelligence_runs'::regclass AND contype='c'
        AND pg_get_constraintdef(oid) LIKE '%wizard_action%';
    SELECT conname INTO STRICT draft_check FROM pg_constraint
      WHERE conrelid='wizard_drafts'::regclass AND contype='c'
        AND pg_get_constraintdef(oid) LIKE '%octet_length%draft%32768%';
    EXECUTE format('ALTER TABLE intelligence_runs DROP CONSTRAINT %I',action_check);
    EXECUTE format('ALTER TABLE wizard_drafts DROP CONSTRAINT %I',draft_check);
END $$;

ALTER TABLE intelligence_runs ADD CONSTRAINT intelligence_runs_action_scope CHECK (
    (session_id IS NOT NULL AND wizard_entry IS NULL AND wizard_action IS NULL)
    OR (session_id IS NULL AND wizard_entry IS NOT NULL AND wizard_action IS NOT NULL
        AND wizard_action BETWEEN 0 AND 255 AND anchors='{}' AND question='' AND tags='{}'
        AND location IN ('workspace','managed') AND total=1));

-- The API still limits compact UTF-8 JSON to 30,000 bytes. JSONB's text
-- representation adds one space per separator, up to 50% for dense arrays.
ALTER TABLE wizard_drafts ADD CONSTRAINT wizard_drafts_payload CHECK (
    jsonb_typeof(draft)='object' AND draft->'system' IS NOT DISTINCT FROM to_jsonb(system)
    AND octet_length(draft::text)<=45000);
