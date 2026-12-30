-- Keep revision pins separate from the exportable, ruleset-validated draft.
-- Retain pins when a referenced document goes away so review fails closed.
ALTER TABLE wizard_drafts
  ADD COLUMN citations jsonb NOT NULL DEFAULT '[]'
    CHECK (jsonb_typeof(citations)='array' AND jsonb_array_length(citations)<=8
           AND octet_length(citations::text)<=4096),
  ADD COLUMN detached_copy boolean NOT NULL DEFAULT false;
