-- Read-only preflight for migration 60. Run on a database at version 59 or
-- later. Report counts only and never print material, account or campaign IDs.
WITH children(kind, workspace_id, campaign_id) AS (
    SELECT 'sessions', workspace_id, campaign_id FROM sessions
    UNION ALL SELECT 'materials', workspace_id, campaign_id FROM materials
    UNION ALL SELECT 'campaign_emojis', workspace_id, campaign_id FROM campaign_emojis
    UNION ALL SELECT 'campaign_access', workspace_id, campaign_id FROM campaign_access
    UNION ALL SELECT 'campaign_owners', workspace_id, campaign_id FROM campaign_owners
    UNION ALL SELECT 'campaign_departures', workspace_id, campaign_id FROM campaign_departures
    UNION ALL SELECT 'memberships', workspace_id, campaign_id FROM memberships
        WHERE campaign_id <> '00000000-0000-0000-0000-000000000000'
    UNION ALL SELECT 'invitations', workspace_id, campaign_id FROM invitations
        WHERE campaign_id <> '00000000-0000-0000-0000-000000000000'
)
SELECT kind AS affected_table, count(*) AS inconsistent_rows
FROM children AS ch
WHERE NOT EXISTS (SELECT FROM campaigns c
    WHERE (c.workspace_id,c.id)=(ch.workspace_id,ch.campaign_id))
GROUP BY kind
UNION ALL
SELECT 'audio_tracks', count(*) FROM audio_tracks t
WHERE NOT EXISTS (SELECT FROM audio_uploads u
    WHERE (u.workspace_id,u.campaign_id,u.session_id,u.track,u.id)
         =(t.workspace_id,t.campaign_id,t.session_id,t.track,t.upload_id))
HAVING count(*) > 0
ORDER BY 1;
