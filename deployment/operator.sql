-- Run as the trusted schema owner after migration 70, on the writer.
-- Grant pwq_operator only to a dedicated unprivileged login per operator.
BEGIN;
CREATE SCHEMA IF NOT EXISTS pwq_ops;
REVOKE ALL ON SCHEMA pwq_ops FROM PUBLIC;
CREATE TABLE IF NOT EXISTS pwq_ops.audit (
 at timestamptz DEFAULT clock_timestamp(), principal name NOT NULL DEFAULT session_user,
 action text NOT NULL, workspace uuid, target uuid, affected bigint
);
CREATE OR REPLACE FUNCTION pwq_ops.support(
 op text, wid uuid, target_id uuid, prior bigint, cap bigint
) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
DECLARE
 result jsonb;
 affected_count bigint;
 current_cap bigint;
BEGIN
 IF op='overview' THEN
   -- Begin shared queue definitions
   WITH active AS (
       SELECT worker_id, status, expires, greatest(created_at,not_before) AS ready_at
       FROM public.inference_jobs WHERE status IN ('queued','running')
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
       FROM public.intelligence_runs WHERE status IN ('queued','running')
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
       FROM public.inference_workers WHERE token_hash IS NOT NULL
   )
   -- End shared queue definitions
   SELECT jsonb_build_object(
     'schema',(SELECT max(version) FROM public.schema_versions),
     'database',jsonb_build_object(
       'connected',(SELECT sum(numbackends) FROM pg_catalog.pg_stat_database),
       'capacity',current_setting('max_connections')::int
         - current_setting('superuser_reserved_connections')::int
         - coalesce(current_setting('reserved_connections',true)::int,0)),
     'workers',workers_recent,'workers_registered',workers_registered,
     'queued',queued,'scheduled',scheduled,'running',running,'expired',expired,
     'oldest_seconds',oldest_queue_seconds,
     'intelligence',jsonb_build_object(
       'queued',intelligence_queued,'running',intelligence_running,
       'expired',intelligence_expired,'overdue',intelligence_overdue,
       'oldest_seconds',intelligence_oldest_queue_seconds)
   ) INTO result FROM jobs CROSS JOIN intelligence CROSS JOIN workers;
   RETURN result;
 ELSIF NOT pg_has_role(session_user,'pwq_operator','USAGE') THEN
   RAISE insufficient_privilege;
 ELSIF op='account' THEN
   SELECT jsonb_build_object('verified',email_verified,
      'devices',(SELECT count(*) FROM public.devices WHERE user_id=target_id AND expires>now()),
      'workspaces',(SELECT count(*) FROM public.memberships WHERE user_id=target_id))
     INTO result FROM public.users WHERE id=target_id;
 ELSIF op='revoke' THEN
   PERFORM id FROM public.users WHERE id=target_id FOR UPDATE;
   IF NOT FOUND THEN RETURN NULL; END IF;
   PERFORM id FROM public.devices WHERE user_id=target_id ORDER BY id FOR UPDATE;
   DELETE FROM public.devices WHERE user_id=target_id;
   GET DIAGNOSTICS affected_count=ROW_COUNT;
   PERFORM pg_notify('pwq_changes_v1','a:'||target_id);
 ELSIF op IN ('campaign','invites','sweep') THEN
   PERFORM id FROM public.campaigns WHERE workspace_id=wid AND id=target_id FOR SHARE;
   IF NOT FOUND THEN RETURN NULL; END IF;
   IF op='campaign' THEN
     SELECT jsonb_build_object(
       'sessions',(SELECT count(*) FROM public.sessions WHERE workspace_id=wid AND campaign_id=target_id AND NOT deleted),
       'invites',(SELECT count(*) FROM public.invitations WHERE workspace_id=wid AND campaign_id=target_id AND expires>now()),
       'reserved_bytes',(SELECT coalesce(sum(CASE WHEN retired THEN received ELSE size END),0) FROM public.audio_uploads WHERE workspace_id=wid AND campaign_id=target_id),
       'expired',count(*) FILTER (WHERE status='running' AND expires<now()),
       'queued',count(*) FILTER (WHERE status='queued' AND greatest(created_at,not_before)<=now()),
       'scheduled',count(*) FILTER (WHERE status='queued' AND greatest(created_at,not_before)>now()))
       INTO result FROM public.inference_jobs WHERE workspace_id=wid AND campaign_id=target_id AND status IN ('queued','running');
   ELSIF op='invites' THEN
     DELETE FROM public.invitations WHERE workspace_id=wid AND campaign_id=target_id AND expires>now();
     GET DIAGNOSTICS affected_count=ROW_COUNT;
     INSERT INTO public.workspace_audit(workspace_id,action) VALUES (wid,'Operator revoked campaign invitations');
   ELSE
     -- Match media/jobs.rs. Never resubmit a model call or cancel a live lease.
     WITH expired AS (
       SELECT id FROM public.inference_jobs WHERE workspace_id=wid AND campaign_id=target_id
         AND status='running' AND expires<now() ORDER BY expires,id LIMIT 50 FOR UPDATE SKIP LOCKED
     )
     UPDATE public.inference_jobs j SET lease=NULL,prompt=CASE WHEN attempts>=3 OR kind='llm' THEN NULL ELSE prompt END,
       status=CASE WHEN attempts>=3 OR kind='llm' THEN 'failed' ELSE 'queued' END,
       worker_id=NULL,expires=NULL FROM expired e WHERE j.id=e.id;
     GET DIAGNOSTICS affected_count=ROW_COUNT;
   END IF;
   IF affected_count>0 THEN PERFORM pg_notify('pwq_changes_v1','w:'||wid); END IF;
 ELSIF op IN ('workspace','limit') THEN
   PERFORM id FROM public.workspaces WHERE id=wid FOR SHARE;
   IF NOT FOUND THEN RETURN NULL; END IF;
   PERFORM pg_advisory_xact_lock(hashtextextended(wid::text,2));
   SELECT operator_limit INTO current_cap FROM public.recording_limits WHERE workspace_id=wid;
   IF op='workspace' THEN
     SELECT jsonb_build_object('limit',current_cap,
       'campaigns',(SELECT count(*) FROM public.campaigns WHERE workspace_id=wid),
       'reserved_bytes',(SELECT coalesce(sum(CASE WHEN retired THEN received ELSE size END),0) FROM public.audio_uploads WHERE workspace_id=wid)) INTO result;
   ELSE
     IF current_cap IS DISTINCT FROM prior THEN RETURN '{"conflict":true}'::jsonb; END IF;
     INSERT INTO public.recording_limits(workspace_id,operator_limit) VALUES(wid,cap)
        ON CONFLICT(workspace_id) DO UPDATE SET operator_limit=excluded.operator_limit;
     INSERT INTO public.workspace_audit(workspace_id,action) VALUES(wid,'Changed operator recording limit');
     PERFORM pg_notify('pwq_changes_v1','w:'||wid);
     affected_count:=1;
   END IF;
 ELSIF op='recovery' THEN
   -- No usernames, mail addresses or challenge material in the log.
   result:='{}'::jsonb;
 ELSE
   RETURN NULL;
 END IF;
 INSERT INTO pwq_ops.audit(action,workspace,target,affected) VALUES(op,wid,target_id,affected_count);
 IF affected_count IS NOT NULL THEN RETURN jsonb_build_object('affected',affected_count); END IF;
 RETURN result;
END $$;
REVOKE ALL ON FUNCTION pwq_ops.support(text,uuid,uuid,bigint,bigint) FROM PUBLIC;
GRANT USAGE ON SCHEMA pwq_ops TO pwq_operator,pwq_observer;
GRANT EXECUTE ON FUNCTION pwq_ops.support(text,uuid,uuid,bigint,bigint) TO pwq_operator;
-- Monitoring logins cannot call the parameterised function at all.
CREATE OR REPLACE FUNCTION pwq_ops.overview() RETURNS jsonb LANGUAGE sql
 SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
 SELECT pwq_ops.support('overview',NULL,NULL,NULL,NULL)
$$;
REVOKE ALL ON FUNCTION pwq_ops.overview() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION pwq_ops.overview() TO pwq_operator,pwq_observer;
-- Operators can provision before enabling any extension. An observer never
-- obtains the pause function, and neither role receives table access.
GRANT EXECUTE ON FUNCTION public.pwq_plugin_status() TO pwq_operator,pwq_observer;
GRANT EXECUTE ON FUNCTION public.pwq_plugin_pause(text,boolean) TO pwq_operator;
COMMIT;
