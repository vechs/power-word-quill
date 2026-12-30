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
   SELECT jsonb_build_object(
     'schema',(SELECT max(version) FROM public.schema_versions),
     'workers',(SELECT count(*) FROM public.inference_workers WHERE last_seen>now()-interval '5 minutes'),
     'queued',count(*) FILTER(WHERE status='queued'),
     'running',count(*) FILTER(WHERE status='running' AND expires>=now()),
     'expired',count(*) FILTER(WHERE status='running' AND expires<now()),
     'oldest_seconds',coalesce(extract(epoch FROM now()-min(created_at) FILTER(WHERE status='queued'))::bigint,0)
   ) INTO result FROM public.inference_jobs WHERE status IN ('queued','running');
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
       'queued',count(*) FILTER (WHERE status='queued'))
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
COMMIT;
