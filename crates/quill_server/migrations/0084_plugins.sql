-- Host-owned v1 extension boundary. Plugin containers never connect here.
CREATE SCHEMA pwq_plugins;
REVOKE ALL ON SCHEMA pwq_plugins FROM PUBLIC;
CREATE TABLE pwq_plugins.installed(
 id text PRIMARY KEY, name text NOT NULL, version text NOT NULL, runtime text NOT NULL,
 required boolean NOT NULL, subscriptions text[] NOT NULL, enabled boolean NOT NULL,
 healthy boolean NOT NULL, checked timestamptz NOT NULL DEFAULT now(), paused boolean NOT NULL DEFAULT false
);
CREATE TABLE pwq_plugins.preferences(
 account uuid REFERENCES public.users ON DELETE CASCADE,
 plugin text REFERENCES pwq_plugins.installed,page text,version text NOT NULL, revision bigint NOT NULL,
 settings jsonb NOT NULL, PRIMARY KEY(account,plugin,page,version)
);
CREATE TABLE pwq_plugins.delivery(
 plugin text REFERENCES pwq_plugins.installed, event uuid, kind text NOT NULL, data jsonb NOT NULL,
 due timestamptz DEFAULT now(), generation bigint DEFAULT 0, attempts int DEFAULT 0,
 created timestamptz NOT NULL DEFAULT now(), PRIMARY KEY(plugin,event)
);
CREATE INDEX plugin_ready ON pwq_plugins.delivery(plugin,due) WHERE attempts<10;
CREATE TABLE pwq_plugins.audit (
 at timestamptz DEFAULT clock_timestamp(), principal name DEFAULT session_user, plugin text, paused boolean
);
CREATE FUNCTION public.pwq_plugin_status() RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT coalesce(jsonb_agg(jsonb_build_object('id',i.id,'name',i.name,'version',i.version,'runtime',i.runtime,
    'required',i.required,'state',CASE WHEN i.paused THEN 'paused'
        WHEN NOT i.healthy OR i.checked<now()-interval '2 minutes' OR EXISTS (
            SELECT FROM pwq_plugins.delivery WHERE plugin=i.id AND attempts>=10) THEN 'degraded'
        ELSE 'ready' END,
    'pending',(SELECT count(*) FROM pwq_plugins.delivery WHERE plugin=i.id)) ORDER BY i.id),'[]')
 FROM pwq_plugins.installed i WHERE enabled
$$;
CREATE FUNCTION public.pwq_plugin_pause(p text, flag boolean) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 IF flag IS NULL THEN RETURN false; END IF;
 UPDATE pwq_plugins.installed SET paused=flag WHERE id=p AND enabled AND NOT required;
 IF NOT FOUND THEN RETURN false; END IF;
 INSERT INTO pwq_plugins.audit(plugin,paused) VALUES(p,flag);
 RETURN true;
END
$$;
REVOKE ALL ON FUNCTION public.pwq_plugin_status(),public.pwq_plugin_pause(text,boolean) FROM PUBLIC;
DO $$
BEGIN
 IF to_regrole('pwq_runtime') IS NOT NULL THEN
    GRANT USAGE ON SCHEMA pwq_plugins TO pwq_runtime;
    GRANT SELECT,INSERT,UPDATE ON pwq_plugins.installed,pwq_plugins.preferences TO pwq_runtime;
    GRANT SELECT,UPDATE,DELETE ON pwq_plugins.delivery TO pwq_runtime;
 END IF;
 IF to_regrole('pwq_operator') IS NOT NULL THEN
    GRANT EXECUTE ON FUNCTION public.pwq_plugin_status(),public.pwq_plugin_pause(text,boolean) TO pwq_operator;
 END IF;
 IF to_regrole('pwq_observer') IS NOT NULL THEN
    GRANT EXECUTE ON FUNCTION public.pwq_plugin_status() TO pwq_observer;
 END IF;
END
$$;

-- An account event never contains names and a session event never contains
-- transcript or recording data. Rollback drops both write and event.
CREATE FUNCTION pwq_plugins.emit() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE payload jsonb; receipt uuid:=gen_random_uuid();
BEGIN
 IF TG_TABLE_NAME='users' THEN payload=jsonb_build_object('account',NEW.id);
 ELSIF TG_TABLE_NAME='campaigns' THEN payload=jsonb_build_object('workspace',NEW.workspace_id,'campaign',NEW.id);
 ELSE
   IF NEW.deleted OR (TG_OP='UPDATE' AND NEW.version=OLD.version) THEN RETURN NEW; END IF;
   payload=jsonb_build_object('workspace',NEW.workspace_id,'campaign',NEW.campaign_id,'session',NEW.id);
 END IF;
 INSERT INTO pwq_plugins.delivery(plugin,event,kind,data)
 SELECT id,receipt,TG_ARGV[0],payload FROM pwq_plugins.installed
 WHERE enabled AND TG_ARGV[0]=ANY(subscriptions);
 RETURN NEW;
END
$$;
CREATE TRIGGER plugin_created AFTER INSERT ON public.users FOR EACH ROW EXECUTE FUNCTION pwq_plugins.emit('account.created.v1');
CREATE TRIGGER plugin_created AFTER INSERT ON public.campaigns FOR EACH ROW EXECUTE FUNCTION pwq_plugins.emit('campaign.created.v1');
CREATE TRIGGER plugin_published AFTER INSERT OR UPDATE OF version ON public.sessions FOR EACH ROW EXECUTE FUNCTION pwq_plugins.emit('session.published.v1');

CREATE FUNCTION public.pwq_plugins_active() RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT EXISTS(SELECT FROM pwq_plugins.installed WHERE enabled)
$$;

CREATE TABLE pwq_plugins.refresh (
 account uuid PRIMARY KEY REFERENCES public.users ON DELETE CASCADE,
 due timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX plugin_refresh_due ON pwq_plugins.refresh(due);
CREATE FUNCTION pwq_plugins.enqueue() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 IF public.pwq_policy_enabled() THEN
   INSERT INTO pwq_plugins.refresh(account) VALUES(NEW.id) ON CONFLICT DO NOTHING;
 END IF;
 RETURN NEW;
END
$$;
CREATE TRIGGER plugin_refresh AFTER INSERT ON public.users FOR EACH ROW EXECUTE FUNCTION pwq_plugins.enqueue();
DO $$
BEGIN
 IF to_regrole('pwq_runtime') IS NOT NULL THEN
   GRANT SELECT,INSERT,UPDATE ON pwq_plugins.refresh TO pwq_runtime;
   GRANT EXECUTE ON FUNCTION public.pwq_plugins_active() TO pwq_runtime;
 END IF;
END
$$;
