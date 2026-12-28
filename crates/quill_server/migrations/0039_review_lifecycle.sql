-- Recheck membership and the payer at every lease boundary. Retiring an
-- entitlement does not revoke access to the user's completed private drafts.
CREATE FUNCTION pwq_run_funded(r intelligence_runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT r.location='workspace' OR EXISTS (
   SELECT FROM intelligence_usage u
   JOIN intelligence_plans p ON p.account=u.account
   WHERE u.run=r.id AND p.region=r.region AND p.valid_until>now() AND NOT u.settled
     AND ((r.location='managed' AND u.account=r.requester)
       OR (r.location='sponsored' AND EXISTS (
          SELECT FROM intelligence_sponsors f
          JOIN memberships owner ON owner.workspace_id=f.workspace_id AND owner.user_id=f.account
          JOIN memberships m ON m.workspace_id=f.workspace_id AND m.user_id=r.requester
          LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(m.workspace_id,r.campaign_id,m.user_id)
          WHERE f.workspace_id=r.workspace_id AND f.account=u.account AND owner.role='owner'
            AND COALESCE(d.rejoined_as,m.role)=ANY(f.roles)))))
$$;
CREATE FUNCTION pwq_retire_plan() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF TG_OP='DELETE' OR NEW.region<>OLD.region OR NEW.valid_until<=now() THEN
    UPDATE intelligence_runs SET status='cancelled',lease=NULL,worker_hash=NULL,batches='[]',drafts='[]'
      WHERE id IN (SELECT run FROM intelligence_usage WHERE account=OLD.account AND NOT settled)
      AND status IN ('queued','running');
 END IF;
 RETURN NULL;
END $$;
CREATE TRIGGER retire_plan AFTER UPDATE OR DELETE ON intelligence_plans
 FOR EACH ROW EXECUTE FUNCTION pwq_retire_plan();

CREATE FUNCTION pwq_retire_worker() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 UPDATE intelligence_runs SET status='failed',lease=NULL,worker_hash=NULL
 WHERE workspace_id=OLD.workspace_id AND worker_hash=OLD.token_hash AND status='running'
 AND location='workspace';
 RETURN NULL;
END $$;
CREATE TRIGGER retire_worker AFTER UPDATE OF token_hash OR DELETE ON inference_workers
 FOR EACH ROW EXECUTE FUNCTION pwq_retire_worker();
CREATE INDEX intelligence_expiring ON intelligence_runs(expires) WHERE status='running';
