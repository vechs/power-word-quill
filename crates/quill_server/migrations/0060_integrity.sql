-- The reverse directions of the workspace and device catalogues are read
-- on every account refresh. Allow an operator to build them concurrently
-- before the normal transactional migration on a large installation.
CREATE INDEX IF NOT EXISTS memberships_by_user ON memberships (user_id, workspace_id);
CREATE INDEX IF NOT EXISTS devices_by_user ON devices (user_id, id);

-- IF NOT EXISTS alone also accepts an interrupted build or an unrelated
-- object with the same name. Refuse to record a successful migration then.
DO $$
DECLARE target record;
BEGIN
    FOR target IN SELECT * FROM (VALUES
        ('memberships_by_user', 'memberships', 'user_id, workspace_id'),
        ('devices_by_user', 'devices', 'user_id, id')
    ) AS candidates(idx, tbl, keys)
    LOOP
        IF NOT EXISTS (
            SELECT FROM pg_index i JOIN pg_class c ON c.oid=i.indexrelid
                JOIN pg_am a ON a.oid=c.relam
            WHERE i.indexrelid=to_regclass(target.idx)
              AND i.indrelid=to_regclass(target.tbl)
              AND i.indisvalid AND i.indisready AND NOT i.indisunique
              AND a.amname='btree' AND i.indpred IS NULL AND i.indexprs IS NULL
              AND (SELECT string_agg(pg_get_indexdef(i.indexrelid, n, true), ', ' ORDER BY n)
                   FROM generate_series(1,i.indnatts) n) = target.keys
        ) THEN
            RAISE EXCEPTION 'Check the definition and validity of index % before migrating', target.idx;
        END IF;
    END LOOP;
END $$;
