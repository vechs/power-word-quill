-- A campaign has exactly one GM, its owner. Preserve old delegations without
-- allowing a former owner to regain a campaign through workspace inheritance.
INSERT INTO campaign_departures(workspace_id,campaign_id,user_id)
SELECT o.workspace_id,o.campaign_id,m.user_id FROM campaign_owners o
JOIN memberships m ON m.workspace_id=o.workspace_id AND m.role='owner'
WHERE o.user_id<>m.user_id ON CONFLICT DO NOTHING;

-- Keep existing non-owner editing access. Invitations and unreviewed group
-- proposals must be issued again with a supported role.
DELETE FROM invitations WHERE role='gm';
DELETE FROM oidc_role_hints WHERE proposed='gm';
UPDATE memberships SET role='editor' WHERE role='gm';
UPDATE campaign_departures SET rejoined_as='editor' WHERE rejoined_as='gm';
UPDATE intelligence_sponsors SET roles=array_remove(roles,'gm') WHERE 'gm'=ANY(roles);
ALTER TABLE memberships ADD CONSTRAINT no_gm_role CHECK(role<>'gm');
ALTER TABLE campaign_departures ADD CONSTRAINT no_gm_rejoin CHECK(rejoined_as<>'gm');
ALTER TABLE invitations ADD CONSTRAINT no_gm_invitation CHECK(role<>'gm');
ALTER TABLE oidc_role_hints ADD CONSTRAINT no_gm_proposal CHECK(proposed<>'gm');

-- Keep an empty relation for managed deployments that replay their historical
-- trigger migrations after the public migrations. No runtime grants remain.
DROP TRIGGER revoke_owner_gm_role ON memberships;
DROP TRIGGER revoke_owner_gm_transfer ON campaign_owners;
DROP TRIGGER revoke_owner_gm_departure ON campaign_departures;
DROP FUNCTION pwq_revoke_owner_gm();
DROP TRIGGER owner_gm_ended ON campaign_gm_grants;
DROP FUNCTION pwq_end_owner_gm();
DELETE FROM campaign_gm_grants;
ALTER TABLE campaign_gm_grants ADD CONSTRAINT retired_gm_grants CHECK(false);

CREATE OR REPLACE VIEW campaign_owner_gms AS
SELECT c.workspace_id,m.user_id,c.id AS campaign_id
FROM campaigns c
LEFT JOIN campaign_owners o ON (o.workspace_id,o.campaign_id)=(c.workspace_id,c.id)
JOIN memberships m ON m.workspace_id=c.workspace_id AND
  (m.user_id=o.user_id OR (o.user_id IS NULL AND m.role='owner'))
LEFT JOIN campaign_departures d ON (d.workspace_id,d.campaign_id,d.user_id)=(c.workspace_id,c.id,m.user_id)
WHERE m.guest_until IS NULL
  AND (m.campaign_id IS NULL OR m.campaign_id=c.id OR d.rejoined_as IS NOT NULL)
  AND (d.user_id IS NULL OR (o.user_id=m.user_id AND d.rejoined_as IS NOT NULL));

DELETE FROM wizard_keys k WHERE NOT EXISTS (SELECT FROM campaign_owner_gms g
 WHERE (g.workspace_id,g.campaign_id,g.user_id)=(k.workspace_id,k.campaign_id,k.issuer));
DELETE FROM public_handouts k WHERE NOT EXISTS (SELECT FROM campaign_owner_gms g
 WHERE (g.workspace_id,g.campaign_id,g.user_id)=(k.workspace_id,k.campaign_id,k.issuer));
UPDATE extension_deliveries k SET status='cancelled' WHERE status='queued'
 AND NOT EXISTS (SELECT FROM campaign_owner_gms g
 WHERE (g.workspace_id,g.campaign_id,g.user_id)=(k.workspace_id,k.campaign_id,k.issuer));

-- Pending offers can span an upgrade. Never restore a retired role or grant.
UPDATE campaign_transfers t
SET restore=jsonb_set(restore-'campaign_gm_grants','{campaign_departures}',
  COALESCE((SELECT jsonb_agg(CASE WHEN d->>'rejoined_as'='gm'
       THEN d || '{"rejoined_as":"editor"}'::jsonb ELSE d END)
     FROM jsonb_array_elements(t.restore->'campaign_departures') d),'[]'::jsonb));
