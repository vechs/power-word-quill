-- A zero allowance explicitly denies a narrower scope. Reservations retain
-- their original recipient and scope even after a completed run is deleted.
CREATE TABLE review_budgets (
 workspace_id uuid NOT NULL, campaign_id uuid, recipient uuid NOT NULL, payer uuid NOT NULL,
 monthly_bytes bigint NOT NULL CHECK(monthly_bytes>=0),
 UNIQUE NULLS NOT DISTINCT(workspace_id,campaign_id,recipient),
 FOREIGN KEY(workspace_id,recipient) REFERENCES memberships ON DELETE CASCADE,
 FOREIGN KEY(workspace_id,payer) REFERENCES memberships ON DELETE CASCADE,
 FOREIGN KEY(workspace_id,campaign_id) REFERENCES campaigns ON DELETE CASCADE
);
ALTER TABLE intelligence_usage ADD COLUMN recipient uuid, ADD COLUMN workspace_id uuid, ADD COLUMN campaign_id uuid;
ALTER TABLE intelligence_runs ADD COLUMN requested_model text;
CREATE INDEX sponsored_month ON intelligence_usage(account,period,workspace_id,recipient);
CREATE OR REPLACE FUNCTION pwq_run_current(r intelligence_runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT EXISTS (SELECT FROM memberships m LEFT JOIN campaign_departures d
 ON (d.workspace_id,d.campaign_id,d.user_id)=(r.workspace_id,r.campaign_id,r.requester)
 WHERE (m.workspace_id,m.user_id)=(r.workspace_id,r.requester)
 AND (m.campaign_id IS NULL OR m.campaign_id=r.campaign_id OR d.rejoined_as IS NOT NULL)
 AND (d.user_id IS NULL OR d.rejoined_as IS NOT NULL)
 AND ((r.location='sponsored' AND COALESCE(d.rejoined_as,m.role)='player') OR COALESCE(d.rejoined_as,m.role) IN ('owner','gm','editor') OR EXISTS (
    SELECT FROM campaign_owners o WHERE (o.workspace_id,o.campaign_id,o.user_id)=(r.workspace_id,r.campaign_id,r.requester))))
 AND NOT EXISTS (SELECT FROM jsonb_each_text(r.anchors) a
 LEFT JOIN sessions s ON (s.workspace_id,s.campaign_id,s.id)=(r.workspace_id,r.campaign_id,a.key::uuid)
 WHERE s.id IS NULL OR s.deleted OR s.version<>a.value::bigint OR
 NOT pwq_job_access(r.workspace_id,r.campaign_id,r.requester,s.id,NULL))
$$;
ALTER FUNCTION pwq_run_funded(intelligence_runs) RENAME TO pwq_role_funded;
CREATE FUNCTION pwq_run_funded(r intelligence_runs) RETURNS boolean LANGUAGE sql STABLE AS $$
 SELECT CASE WHEN r.location='sponsored' AND EXISTS (
  SELECT FROM review_budgets b WHERE b.workspace_id=r.workspace_id AND b.recipient=r.requester
  AND (b.campaign_id IS NULL OR b.campaign_id=r.campaign_id)
 ) THEN EXISTS(
   SELECT FROM intelligence_usage u JOIN intelligence_plans p ON p.account=u.account
   JOIN memberships m ON m.workspace_id=r.workspace_id AND m.user_id=u.account
   WHERE u.run=r.id AND p.region=r.region AND p.valid_until>now() AND NOT u.settled
   AND m.role='owner' AND u.recipient=r.requester AND u.account=(
     SELECT CASE WHEN b.monthly_bytes>0 THEN b.payer END FROM review_budgets b WHERE b.workspace_id=r.workspace_id AND b.recipient=r.requester
      AND (b.campaign_id IS NULL OR b.campaign_id=r.campaign_id)
      ORDER BY b.campaign_id NULLS LAST LIMIT 1))
 ELSE pwq_role_funded(r) END
$$;
