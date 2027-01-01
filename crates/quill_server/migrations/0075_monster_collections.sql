-- Author-owned reusable monsters. A null workspace is personal only. These
-- entries have no campaign key, relay destination, citations or review grant.
CREATE TABLE wizard_monsters (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    author uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    workspace_id uuid REFERENCES workspaces ON DELETE CASCADE,
    -- Library copies survive a membership change. Only the original author
    -- can edit after regaining access. Deleting a workspace/account cascades.
    version bigint NOT NULL DEFAULT 1 CHECK(version>0),
    shared boolean NOT NULL DEFAULT false CHECK(workspace_id IS NOT NULL OR NOT shared),
    collection text NOT NULL DEFAULT ''
        CHECK(octet_length(collection)<=256 AND
            (collection='' OR collection ~ '^[^/[:cntrl:]]{1,48}(/[^/[:cntrl:]]{1,48}){0,5}$')),
    draft jsonb NOT NULL CHECK (
        jsonb_typeof(draft)='object' AND draft @> '{"system":"pf2e","kind":"monster"}'
        AND octet_length(draft::text)<=45000)
);
CREATE INDEX wizard_monsters_author ON wizard_monsters(author,workspace_id);
CREATE INDEX wizard_monsters_library ON wizard_monsters(workspace_id) WHERE shared;
