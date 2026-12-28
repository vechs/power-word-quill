-- One MVCC snapshot for the installation. Keep identifiers, names, files,
-- capabilities, prompts and results out of both the result and metric labels.
WITH usage AS (
    SELECT workspace_id, sum(received) AS received,
           sum(CASE WHEN retired THEN received ELSE size END) AS reserved,
           count(*) FILTER (WHERE NOT retired AND received<size) AS pending
    FROM audio_uploads GROUP BY workspace_id
), limits AS (
    SELECT least(l.owner_limit,l.operator_limit) AS cap, u.received,
           coalesce(u.reserved,0) AS reserved, u.pending
    FROM workspaces w
    LEFT JOIN usage u ON u.workspace_id=w.id
    LEFT JOIN recording_limits l ON l.workspace_id=w.id
), space AS (
    SELECT count(*) FILTER (WHERE cap IS NULL) AS unlimited,
           count(*) FILTER (WHERE reserved*5<cap*4) AS normal,
           count(*) FILTER (WHERE reserved*5>=cap*4 AND reserved<cap) AS high,
           count(*) FILTER (WHERE reserved>=cap) AS full,
           coalesce(sum(received),0)::bigint AS received_bytes,
           coalesce(sum(reserved),0)::bigint AS reserved_bytes,
           coalesce(sum(pending),0)::bigint AS pending_uploads
    FROM limits
), maintenance AS (
    -- Mirror the offline media audit and pruning predicates. A recent staged
    -- write protects even an old partial upload. Never walk the bucket here.
    SELECT (SELECT count(*) FROM audio_uploads u
            WHERE u.received<u.size AND u.updated_at<now()-interval '7 days'
                AND (NOT u.retired OR u.parts>0)
                AND NOT EXISTS (SELECT FROM audio_staging s WHERE s.upload_id=u.id
                    AND s.touched>=now()-interval '7 days')) AS stale_uploads,
           (SELECT count(*) FROM audio_staging s
            WHERE s.touched<now()-interval '7 days'
                AND NOT EXISTS (SELECT FROM audio_chunks c WHERE c.upload_id=s.upload_id
                    AND c.start_byte=s.start_byte AND c.digest=s.digest)) AS stale_staged_chunks,
           (SELECT count(*) FROM deleted_chunks) AS pending_deletions
), active AS (
    SELECT worker_id, status, expires, greatest(created_at,not_before) AS ready_at
    FROM inference_jobs WHERE status IN ('queued','running')
), jobs AS (
    SELECT count(*) FILTER (WHERE status='queued' AND ready_at<=now()) AS queued,
           count(*) FILTER (WHERE status='queued' AND ready_at>now()) AS scheduled,
           count(*) FILTER (WHERE status='running' AND expires>now()) AS running,
           count(*) FILTER (WHERE status='running' AND (expires IS NULL OR expires<=now())) AS expired,
           coalesce(floor(extract(epoch FROM now()-min(ready_at)
               FILTER (WHERE status='queued' AND ready_at<=now()))),0)::bigint AS oldest_queue_seconds
    FROM active
), reviews AS (
    -- "updated" is reset on every new step and manual retry. The original
    -- creation time would count time spent successfully processing evidence.
    SELECT workspace_id, worker_hash, updated, location='workspace' AS local_worker,
           CASE WHEN deadline<=now() THEN 'overdue'
                WHEN status='queued' THEN 'queued'
                WHEN expires>now() AND lease IS NOT NULL AND worker_hash IS NOT NULL THEN 'running'
                ELSE 'expired' END AS state
    FROM intelligence_runs WHERE status IN ('queued','running')
), intelligence AS (
    SELECT count(*) FILTER (WHERE state='queued') AS intelligence_queued,
           count(*) FILTER (WHERE state='running') AS intelligence_running,
           count(*) FILTER (WHERE state='expired') AS intelligence_expired,
           count(*) FILTER (WHERE state='overdue') AS intelligence_overdue,
           count(*) FILTER (WHERE state='running' AND local_worker) AS intelligence_workspace,
           count(*) FILTER (WHERE state='running' AND NOT local_worker) AS intelligence_managed,
           greatest(0,floor(extract(epoch FROM now()-min(updated)
                FILTER (WHERE state='queued'))))::bigint AS intelligence_oldest_queue_seconds
    FROM reviews
), workers AS (
    SELECT count(*) AS workers_registered,
           count(*) FILTER (WHERE last_seen>=now()-interval '5 minutes' OR
                 id IN (SELECT worker_id FROM active WHERE status='running' AND expires>now()) OR
                 (workspace_id,token_hash) IN (SELECT workspace_id,worker_hash FROM reviews
                      WHERE local_worker AND state='running')) AS workers_recent
    FROM inference_workers WHERE token_hash IS NOT NULL
)
SELECT * FROM space CROSS JOIN maintenance CROSS JOIN jobs CROSS JOIN intelligence CROSS JOIN workers
