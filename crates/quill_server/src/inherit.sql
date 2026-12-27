WITH inherited AS (
    SELECT m.workspace_id w,m.campaign_id c,m.id,
           CASE WHEN p.shared THEN 'campaign' ELSE 'private' END audience,p.allow_clone
    FROM materials m CROSS JOIN LATERAL document_policy($1,m.workspace_id,m.campaign_id) p
    WHERE m.author=$1 AND m.inherit_access
      AND ($2::uuid IS NULL OR m.workspace_id=$2) AND ($3::uuid IS NULL OR m.campaign_id=$3)
), changed AS (
    UPDATE materials m SET visibility=i.audience,allow_clone=i.allow_clone,version=m.version+1
    FROM inherited i WHERE (m.workspace_id,m.campaign_id,m.id)=(i.w,i.c,i.id)
    AND m.inherit_access AND (m.visibility,m.allow_clone) IS DISTINCT FROM (i.audience,i.allow_clone)
    RETURNING m.workspace_id
), pages AS (
    SELECT k.id,k.workspace_id IS NOT NULL AND p.shared AS shared,p.allow_clone
    FROM knowledge_pages k CROSS JOIN LATERAL document_policy($1,k.workspace_id,NULL) p
    WHERE k.author=$1 AND k.inherit_access AND $3 IS NULL AND ($2 IS NULL OR k.workspace_id=$2)
), updated AS (
    UPDATE knowledge_pages k SET shared=p.shared,allow_clone=p.allow_clone,version=version+1
    FROM pages p WHERE k.id=p.id AND k.inherit_access
      AND (k.shared,k.allow_clone) IS DISTINCT FROM (p.shared,p.allow_clone)
    RETURNING k.workspace_id
)
SELECT workspace_id FROM changed UNION SELECT workspace_id FROM updated WHERE workspace_id IS NOT NULL
