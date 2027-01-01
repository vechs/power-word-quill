-- Keep GM library organisation outside the ruleset document. Neither Foundry
-- review nor copying a ruleset template should carry internal PWQ metadata.
ALTER TABLE wizard_drafts
  ADD COLUMN status text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','saved')),
  ADD COLUMN collection text NOT NULL DEFAULT ''
    CHECK (octet_length(collection) <= 256 AND
           (collection = '' OR collection ~ '^[^/[:cntrl:]]{1,48}(/[^/[:cntrl:]]{1,48}){0,5}$'));
