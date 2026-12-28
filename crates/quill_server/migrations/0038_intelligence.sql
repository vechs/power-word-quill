-- Source revisions are pinned for every step, including synthesis. Only one
-- provider call is in flight for a run, irrespective of the replica count.
CREATE TABLE intelligence_runs (
 id uuid PRIMARY KEY, workspace_id uuid NOT NULL, campaign_id uuid NOT NULL,
 session_id uuid NOT NULL, requester uuid NOT NULL, version bigint NOT NULL,
 operation_id uuid NOT NULL, fingerprint bytea NOT NULL,
 UNIQUE (workspace_id, requester, operation_id),
 FOREIGN KEY (workspace_id,requester) REFERENCES memberships ON DELETE CASCADE,
 FOREIGN KEY (workspace_id,campaign_id,session_id) REFERENCES sessions ON DELETE CASCADE,
 location text NOT NULL CHECK(location IN ('workspace','managed','sponsored')),
 region text, question text NOT NULL, tags text[] NOT NULL, anchors jsonb NOT NULL,
 batches jsonb NOT NULL, drafts jsonb NOT NULL DEFAULT '[]',
 completed integer NOT NULL DEFAULT 0, total integer NOT NULL, synthesis boolean DEFAULT false NOT NULL,
 status text NOT NULL DEFAULT 'queued' CHECK(status IN ('queued','running','completed','failed','cancelled','stale')),
 lease uuid, expires timestamptz, worker_hash bytea,
 created timestamptz NOT NULL DEFAULT now(), updated timestamptz NOT NULL DEFAULT now(),
 deadline timestamptz NOT NULL DEFAULT now()+interval '24 hours',
 input_tokens bigint DEFAULT 0 NOT NULL, output_tokens bigint DEFAULT 0 NOT NULL,
 bytes bigint NOT NULL, model text
);
CREATE INDEX intelligence_history ON intelligence_runs(workspace_id,campaign_id,session_id,requester,created DESC);
CREATE INDEX intelligence_queue ON intelligence_runs(region,updated) WHERE status='queued';
CREATE INDEX intelligence_deadlines ON intelligence_runs(deadline) WHERE status IN ('queued','running','failed');

-- An operator provisions a paid account. This never grants campaign access.
CREATE TABLE intelligence_plans (
 account uuid PRIMARY KEY REFERENCES users ON DELETE CASCADE,
 monthly_bytes bigint NOT NULL CHECK(monthly_bytes>0), valid_until timestamptz NOT NULL,
 region text NOT NULL CHECK(region ~ '^[a-z0-9-]{1,48}$')
);
CREATE TABLE intelligence_sponsors (
 workspace_id uuid PRIMARY KEY, account uuid NOT NULL, roles text[] NOT NULL,
 FOREIGN KEY (workspace_id,account) REFERENCES memberships ON DELETE CASCADE
);
-- Keep usage separate from content. Deleting a session cannot restore spent credit.
CREATE TABLE intelligence_usage (
 run uuid PRIMARY KEY, account uuid NOT NULL REFERENCES users ON DELETE CASCADE,
 period date NOT NULL DEFAULT date_trunc('month',now() AT TIME ZONE 'UTC')::date,
 bytes bigint NOT NULL CHECK(bytes>0), settled boolean NOT NULL DEFAULT false
);
CREATE INDEX intelligence_month ON intelligence_usage(account,period);

CREATE FUNCTION pwq_run_current(r intelligence_runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT EXISTS (SELECT FROM memberships m LEFT JOIN campaign_departures d
 ON (d.workspace_id,d.campaign_id,d.user_id)=(r.workspace_id,r.campaign_id,r.requester)
 WHERE (m.workspace_id,m.user_id)=(r.workspace_id,r.requester)
 AND (m.campaign_id IS NULL OR m.campaign_id=r.campaign_id OR d.rejoined_as IS NOT NULL)
 AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
 AND (COALESCE(d.rejoined_as,m.role) IN ('owner','gm','editor') OR EXISTS (
    SELECT FROM campaign_owners o WHERE (o.workspace_id,o.campaign_id,o.user_id)=(r.workspace_id,r.campaign_id,r.requester))))
 AND NOT EXISTS (SELECT FROM jsonb_each_text(r.anchors) a
 LEFT JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(r.workspace_id,r.campaign_id,a.key::uuid)
 WHERE s.id IS NULL OR s.deleted OR s.version<>a.value::bigint OR
 NOT pwq_job_access(r.workspace_id,r.campaign_id,r.requester,s.id,NULL))
$$;

-- Retire work on source edits, including when an earlier session supplied
-- evidence to a question. A task result can never reopen an invalidated run.
CREATE FUNCTION pwq_invalidate_review() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 UPDATE intelligence_runs SET status='stale',lease=NULL,worker_hash=NULL,batches='[]',drafts='[]',question=''
 WHERE workspace_id=OLD.workspace_id AND campaign_id=OLD.campaign_id
 AND anchors ? OLD.id::text AND status NOT IN ('stale','cancelled');
 RETURN NULL;
END $$;
CREATE TRIGGER invalidate_review AFTER UPDATE OF version,deleted OR DELETE ON sessions
 FOR EACH ROW EXECUTE FUNCTION pwq_invalidate_review();
CREATE FUNCTION pwq_release_review() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 DELETE FROM intelligence_usage WHERE run=OLD.id AND NOT settled;
 RETURN NULL;
END $$;
CREATE TRIGGER release_review AFTER DELETE ON intelligence_runs FOR EACH ROW EXECUTE FUNCTION pwq_release_review();
CREATE TRIGGER refund_review AFTER UPDATE OF status ON intelligence_runs FOR EACH ROW
 WHEN (NEW.status IN ('stale','cancelled','failed')) EXECUTE FUNCTION pwq_release_review();
