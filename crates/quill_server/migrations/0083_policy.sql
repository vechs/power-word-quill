-- Generic, opt-in policy provider v1. These tables are outside application
-- table grants. Installing the migration alone changes no allowances.
CREATE SCHEMA pwq_policy;
REVOKE ALL ON SCHEMA pwq_policy FROM PUBLIC;
CREATE TABLE pwq_policy.activation (
    singleton boolean PRIMARY KEY CHECK (singleton)
);
CREATE TABLE pwq_policy.accounts (
    id uuid PRIMARY KEY REFERENCES public.users ON DELETE CASCADE,
    revision bigint NOT NULL DEFAULT 0,
    expires timestamptz,
    snapshot jsonb,
    owned bigint NOT NULL DEFAULT 0 CHECK (owned>=0),
    bytes bigint NOT NULL DEFAULT 0 CHECK (bytes>=0)
);
CREATE TABLE pwq_policy.scopes (
    workspace uuid, campaign uuid, payer uuid NOT NULL REFERENCES public.users,
    bytes bigint NOT NULL DEFAULT 0 CHECK(bytes>=0), PRIMARY KEY(workspace,campaign)
);
CREATE INDEX policy_scopes_payer ON pwq_policy.scopes(payer);

CREATE FUNCTION public.pwq_policy_enabled() RETURNS boolean
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
    SELECT EXISTS(SELECT FROM pwq_policy.activation)
$$;

-- Lock the allowance and its counters in the same row. A withdrawn or
-- expired grant still permits deletions and changes with no net growth.
CREATE FUNCTION pwq_policy.charge(p uuid, slots bigint, added bigint) RETURNS void
 LANGUAGE plpgsql SET search_path=pg_catalog AS $$
DECLARE a pwq_policy.accounts;
BEGIN
    IF slots=0 AND added=0 THEN RETURN; END IF;
    UPDATE pwq_policy.accounts SET bytes=bytes+added, owned=owned+slots
        WHERE id=p RETURNING * INTO STRICT a;
    IF slots>0 OR added>0 THEN
        IF a.expires IS NULL OR a.expires<=clock_timestamp() THEN
            RAISE EXCEPTION 'Resource policy unavailable';
        END IF;
        IF slots>0 AND a.owned>(a.snapshot#>>'{allowances,campaigns.owned}')::bigint THEN
            RAISE EXCEPTION 'Owned campaign allowance exhausted';
        END IF;
        IF added>0 AND a.bytes+coalesce((a.snapshot#>>'{carry_over,storage_bytes}')::bigint,0)
               >(a.snapshot#>>'{allowances,storage.bytes}')::bigint THEN
            RAISE EXCEPTION 'Storage allowance exhausted';
        END IF;
    END IF;
END $$;

CREATE FUNCTION pwq_policy.scope_changed() RETURNS trigger
 LANGUAGE plpgsql SET search_path=pg_catalog AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD.payer=NEW.payer THEN
        PERFORM pwq_policy.charge(NEW.payer,0,NEW.bytes-OLD.bytes);
    ELSE
        IF TG_OP<>'INSERT' THEN
            PERFORM pwq_policy.charge(OLD.payer,-1,-OLD.bytes);
        END IF;
        IF TG_OP<>'DELETE' THEN
            PERFORM pwq_policy.charge(NEW.payer,1,NEW.bytes);
        END IF;
    END IF;
    RETURN NULL;
END $$;

-- A staged campaign stays with its sender until acceptance. The owner
-- change moves the entire scope once, before its child rows change keys.
CREATE FUNCTION pwq_policy.ownership() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE p uuid;
BEGIN
    IF TG_TABLE_NAME='users' THEN
        INSERT INTO pwq_policy.accounts(id) VALUES(NEW.id);
    ELSIF TG_TABLE_NAME='memberships' THEN
        UPDATE pwq_policy.scopes s SET payer=NEW.user_id
          WHERE workspace=NEW.workspace_id AND payer<>NEW.user_id AND NOT EXISTS(
            SELECT FROM public.campaign_owners o
              WHERE (o.workspace_id,o.campaign_id)=(s.workspace,s.campaign));
    ELSIF TG_TABLE_NAME='campaign_owners' THEN
        -- Resolve the final scope after a legacy delegation is removed.
        UPDATE pwq_policy.scopes s SET payer=g.user_id FROM public.campaign_owner_gms g
         WHERE (s.workspace,s.campaign)=(coalesce(NEW.workspace_id,OLD.workspace_id),
                                      coalesce(NEW.campaign_id,OLD.campaign_id))
           AND (g.workspace_id,g.campaign_id)=(s.workspace,s.campaign) AND s.payer<>g.user_id;
    ELSIF TG_OP='DELETE' THEN
        DELETE FROM pwq_policy.scopes WHERE (workspace,campaign)=(OLD.workspace_id,OLD.id);
    ELSE
        SELECT coalesce(
            (SELECT t.sender FROM public.campaign_transfers t WHERE t.staging=NEW.workspace_id AND t.campaign_id=NEW.id),
            (SELECT t.sender FROM public.campaign_transfers t WHERE t.staging=OLD.workspace_id
               AND (t.workspace_id,t.campaign_id)=(NEW.workspace_id,NEW.id) AND t.restore?'legacy'),
            (SELECT g.user_id FROM public.campaign_owner_gms g
               WHERE (g.workspace_id,g.campaign_id)=(NEW.workspace_id,NEW.id))
        ) INTO p;
        IF TG_OP='INSERT' THEN
            INSERT INTO pwq_policy.scopes(workspace,campaign,payer) VALUES(NEW.workspace_id,NEW.id,p);
        ELSE
            UPDATE pwq_policy.scopes SET workspace=NEW.workspace_id,campaign=NEW.id,payer=p
              WHERE (workspace,campaign)=(OLD.workspace_id,OLD.id);
            IF NOT FOUND THEN RAISE EXCEPTION 'Missing campaign meter'; END IF;
        END IF;
    END IF;
    RETURN NULL;
END $$;

CREATE FUNCTION pwq_policy.track_bytes() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE before_size bigint:=0; after_size bigint:=0;
BEGIN
    IF TG_TABLE_NAME='knowledge_pages' THEN
        IF TG_OP='UPDATE' AND OLD.author=NEW.author THEN
            PERFORM pwq_policy.charge(NEW.author,0,octet_length(NEW.body)-octet_length(OLD.body));
        ELSE
            IF TG_OP<>'INSERT' THEN PERFORM pwq_policy.charge(OLD.author,0,-octet_length(OLD.body)); END IF;
            IF TG_OP<>'DELETE' THEN PERFORM pwq_policy.charge(NEW.author,0,octet_length(NEW.body)); END IF;
        END IF;
        RETURN NULL;
    ELSIF TG_TABLE_NAME='audio_uploads' THEN
        before_size:=coalesce(OLD.size,0);
        after_size:=coalesce(NEW.size,0);
    ELSE
        before_size:=coalesce(octet_length(OLD.body::text),0);
        after_size:=coalesce(octet_length(NEW.body::text),0);
    END IF;
    IF TG_OP='UPDATE' AND (OLD.workspace_id,OLD.campaign_id)<>(NEW.workspace_id,NEW.campaign_id)
        AND EXISTS (SELECT FROM pwq_policy.scopes WHERE (workspace,campaign)=(OLD.workspace_id,OLD.campaign_id)) THEN
        -- Independent moves reassign bytes. A parent transfer already moved
        -- the entire meter and removed the old key.
        UPDATE pwq_policy.scopes SET bytes=bytes-before_size
          WHERE (workspace,campaign)=(OLD.workspace_id,OLD.campaign_id);
        before_size:=0;
    END IF;
    IF before_size<>after_size THEN
        UPDATE pwq_policy.scopes SET bytes=bytes+after_size-before_size
         WHERE (workspace,campaign)=(coalesce(NEW.workspace_id,OLD.workspace_id),
                                     coalesce(NEW.campaign_id,OLD.campaign_id));
        IF NOT FOUND AND TG_OP<>'DELETE' THEN RAISE EXCEPTION 'Missing campaign meter'; END IF;
    END IF;
    RETURN NULL;
END $$;

-- Offline operator action. Install the hooks only on a dedicated writer.
-- Refuse a mixed provider and do not rewrite any commercial migration.
CREATE FUNCTION public.pwq_enable_policy() RETURNS void
 LANGUAGE plpgsql SET search_path=pg_catalog AS $$
BEGIN
    PERFORM pg_advisory_xact_lock(80818283);
    IF public.pwq_entitlement_version()<>0 OR to_regnamespace('cloud') IS NOT NULL THEN
        RAISE EXCEPTION 'Existing managed provider';
    END IF;
    IF EXISTS (SELECT FROM pg_roles WHERE rolname='pwq_runtime') THEN
        GRANT EXECUTE ON FUNCTION public.pwq_apply_policy(uuid,jsonb),
           public.pwq_policy_reserve(uuid,uuid,text,int,int),public.pwq_policy_settle(uuid,uuid,text,int,int),
           public.pwq_policy_summary(uuid),public.pwq_policy_aliases(),public.pwq_policy_allows(uuid,text),
           public.pwq_policy_mcp_call(uuid),public.pwq_policy_upload(uuid,text) TO pwq_runtime;
    END IF;
    IF public.pwq_policy_enabled() THEN RETURN; END IF;
    LOCK TABLE public.users, public.memberships, public.campaigns, public.campaign_transfers,
       public.campaign_owners, public.sessions, public.materials, public.knowledge_pages,
       public.campaign_resources, public.audio_uploads, public.intelligence_plans IN SHARE ROW EXCLUSIVE MODE;
    IF EXISTS (SELECT FROM public.campaign_transfers) THEN
        RAISE EXCEPTION 'Resolve staged transfers before activation';
    END IF;
    IF EXISTS (SELECT FROM public.intelligence_runs WHERE location<>'workspace' AND status IN ('queued','running')) THEN
        RAISE EXCEPTION 'Drain paid jobs before activation';
    END IF;
    INSERT INTO pwq_policy.activation VALUES (true);
    INSERT INTO pwq_policy.accounts(id) SELECT id FROM public.users;
    INSERT INTO pwq_policy.scopes(workspace,campaign,payer,bytes)
      SELECT c.workspace_id,c.id,g.user_id,coalesce(b.total,0)
      FROM public.campaigns c LEFT JOIN public.campaign_owner_gms g
          ON (c.workspace_id,c.id)=(g.workspace_id,g.campaign_id)
      LEFT JOIN (
        SELECT workspace_id,campaign_id,sum(n) AS total FROM (
          SELECT workspace_id,campaign_id,size AS n FROM public.audio_uploads UNION ALL
          SELECT workspace_id,campaign_id,octet_length(body::text) FROM public.sessions UNION ALL
          SELECT workspace_id,campaign_id,octet_length(body::text) FROM public.materials UNION ALL
          SELECT workspace_id,campaign_id,octet_length(body::text) FROM public.campaign_resources
        ) items GROUP BY workspace_id,campaign_id
      ) b ON (c.workspace_id,c.id)=(b.workspace_id,b.campaign_id);
    UPDATE pwq_policy.accounts a SET owned=t.n,bytes=t.total FROM (
        SELECT payer,count(*) AS n,sum(bytes) AS total FROM pwq_policy.scopes GROUP BY payer
    ) t WHERE t.payer=a.id;
    UPDATE pwq_policy.accounts a SET bytes=bytes+t.total FROM (
        SELECT author,sum(octet_length(body)) AS total FROM public.knowledge_pages GROUP BY author
    ) t WHERE t.author=a.id;
    CREATE TRIGGER account_meter AFTER INSERT ON public.users FOR EACH ROW EXECUTE FUNCTION pwq_policy.ownership();
    CREATE TRIGGER owner_meter AFTER INSERT OR UPDATE OF role ON public.memberships FOR EACH ROW
       WHEN (NEW.role='owner') EXECUTE FUNCTION pwq_policy.ownership();
    CREATE CONSTRAINT TRIGGER delegate_meter AFTER INSERT OR UPDATE OR DELETE ON public.campaign_owners
       DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pwq_policy.ownership();
    CREATE TRIGGER campaign_meter AFTER INSERT OR UPDATE OF workspace_id,id OR DELETE ON public.campaigns
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.ownership();
    CREATE TRIGGER charge AFTER INSERT OR UPDATE OR DELETE ON pwq_policy.scopes
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.scope_changed();
    CREATE TRIGGER page_meter AFTER INSERT OR UPDATE OF body,author OR DELETE ON public.knowledge_pages
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.track_bytes();
    CREATE TRIGGER audio_meter AFTER INSERT OR UPDATE OF size,workspace_id,campaign_id OR DELETE ON public.audio_uploads
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.track_bytes();
    -- Sort after register_campaign for older publishers.
    CREATE TRIGGER zz_session_meter AFTER INSERT OR UPDATE OF body,workspace_id,campaign_id OR DELETE ON public.sessions
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.track_bytes();
    CREATE TRIGGER material_meter AFTER INSERT OR UPDATE OF body,workspace_id,campaign_id OR DELETE ON public.materials
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.track_bytes();
    CREATE TRIGGER resource_meter AFTER INSERT OR UPDATE OF body,workspace_id,campaign_id OR DELETE ON public.campaign_resources
       FOR EACH ROW EXECUTE FUNCTION pwq_policy.track_bytes();
END $$;
REVOKE ALL ON FUNCTION public.pwq_enable_policy() FROM PUBLIC;

-- Provider version and revision are independent of the public schema.
-- Replaying an identical snapshot is safe. Regressions, conflicting
-- revisions and expired policies cannot change allowances.
CREATE FUNCTION public.pwq_apply_policy(p uuid,s jsonb) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE a pwq_policy.accounts; until_at timestamptz; k text;
        caps jsonb:=s->'capabilities'; limits jsonb:=s->'allowances';
BEGIN
    IF NOT public.pwq_policy_enabled() OR (s->'version'='1'::jsonb
        AND jsonb_typeof(s->'revision')='number' AND (s->>'revision')::bigint>0
        AND jsonb_typeof(s->'tier')='string' AND length(s->>'tier') BETWEEN 1 AND 128
        AND jsonb_typeof(s->'valid_until')='string'
        AND (s->>'valid_until')~'^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+(Z|[+-][0-9]{2}:[0-9]{2})$'
        AND jsonb_typeof(limits)='object' AND jsonb_typeof(caps)='object'
        AND jsonb_typeof(s->'rates')='array' AND jsonb_array_length(s->'rates')<=256
        AND octet_length(s::text)<=1048576) IS NOT TRUE THEN RETURN false; END IF;
    until_at:=(s->>'valid_until')::timestamptz;
    IF until_at<=clock_timestamp() THEN RETURN false; END IF;
    FOREACH k IN ARRAY ARRAY['campaigns.owned','storage.bytes','models.monthly_bytes','models.monthly_usd_micros',
        'wizard.actor_mib','wizard.item_mib','wizard.scene_mib','api.calls_per_minute'] LOOP
        IF k='campaigns.owned' AND limits->k='null'::jsonb THEN CONTINUE; END IF;
        IF (k LIKE 'wizard.%' OR k='api.calls_per_minute') AND NOT limits?k THEN CONTINUE; END IF;
        IF jsonb_typeof(limits->k) IS DISTINCT FROM 'number' OR (limits->>k)::bigint<0 THEN RETURN false; END IF;
    END LOOP;
    FOREACH k IN ARRAY ARRAY['managed.relay','hosted.mcp','developer.api'] LOOP
        IF jsonb_typeof(caps->k) IS DISTINCT FROM 'boolean' THEN RETURN false; END IF;
    END LOOP;
    IF s?'carry_over' AND (jsonb_typeof(s#>'{carry_over,storage_bytes}')='number'
       AND (s#>>'{carry_over,storage_bytes}')::bigint>=0
       AND jsonb_typeof(s#>'{carry_over,used_usd_micros}')='number'
       AND (s#>>'{carry_over,used_usd_micros}')::bigint>=0
       AND (s#>>'{carry_over,period}')~'^[0-9]{4}-[0-9]{2}-01$'
       AND (s#>>'{carry_over,period}')::date IS NOT NULL) IS NOT TRUE THEN RETURN false; END IF;
    IF EXISTS(SELECT FROM jsonb_array_elements(s->'rates') r
        WHERE (jsonb_typeof(r->'model')='string' AND (r->>'model')~'^[a-zA-Z0-9._:-]{1,80}$'
          AND jsonb_typeof(r->'input')='number' AND (r->>'input')::bigint>=0
          AND jsonb_typeof(r->'output')='number' AND (r->>'output')::bigint>=0
          AND greatest((r->>'input')::bigint,(r->>'output')::bigint)>0) IS NOT TRUE)
        OR (SELECT count(DISTINCT r->>'model') FROM jsonb_array_elements(s->'rates') r)<>jsonb_array_length(s->'rates')
        OR ((limits->>'models.monthly_bytes')::bigint>0 AND
              ((s->>'region')~'^[a-z0-9-]{1,48}$') IS NOT TRUE) THEN RETURN false; END IF;
    SELECT * INTO a FROM pwq_policy.accounts WHERE id=p FOR UPDATE;
    IF NOT FOUND OR a.revision>(s->>'revision')::bigint THEN RETURN false; END IF;
    IF a.revision=(s->>'revision')::bigint THEN RETURN a.snapshot=s; END IF;
    UPDATE pwq_policy.accounts SET snapshot=s, revision=(s->>'revision')::bigint, expires=until_at WHERE id=p;
    IF (limits->>'models.monthly_bytes')::bigint>0 AND (limits->>'models.monthly_usd_micros')::bigint>0
          AND jsonb_array_length(s->'rates')>0 THEN
        INSERT INTO public.intelligence_plans(account,monthly_bytes,region,valid_until)
           VALUES(p,(limits->>'models.monthly_bytes')::bigint,s->>'region',until_at)
           ON CONFLICT(account) DO UPDATE SET monthly_bytes=excluded.monthly_bytes,
              region=excluded.region,valid_until=excluded.valid_until;
    ELSE
        DELETE FROM public.intelligence_plans WHERE account=p;
    END IF;
    IF (a.snapshot-'revision'-'valid_until') IS DISTINCT FROM (s-'revision'-'valid_until') THEN
        PERFORM pg_notify('pwq_changes_v1','a:'||p::text);
    END IF;
    RETURN true;
EXCEPTION WHEN data_exception THEN RETURN false;
END $$;
REVOKE ALL ON FUNCTION public.pwq_apply_policy(uuid,jsonb) FROM PUBLIC;

-- Keep monetary holds when a worker disappears after fetching the prompt.
-- Rates and UTC billing period are pinned to the exact lease, so a plan
-- change or a retry cannot silently erase spending.
CREATE TABLE pwq_policy.holds (
    lease uuid PRIMARY KEY, job uuid NOT NULL,
    payer uuid NOT NULL REFERENCES public.users ON DELETE CASCADE,
    period date NOT NULL, model text NOT NULL, context_size integer NOT NULL,
    max_output integer NOT NULL, rate_in bigint NOT NULL, rate_out bigint NOT NULL,
    reserved bigint NOT NULL CHECK(reserved>0),
    charged bigint CHECK(charged BETWEEN 0 AND reserved)
);
CREATE INDEX policy_month ON pwq_policy.holds(payer,period);
CREATE FUNCTION pwq_policy.month_start() RETURNS date LANGUAGE sql STABLE AS $$
    SELECT date_trunc('month',now() AT TIME ZONE 'UTC')::date
$$;
CREATE FUNCTION pwq_policy.spent(p uuid,s jsonb) RETURNS bigint LANGUAGE sql STABLE AS $$
    SELECT coalesce(sum(coalesce(charged,reserved)),0)::bigint+
        CASE WHEN (s#>>'{carry_over,period}')::date=pwq_policy.month_start()
             THEN (s#>>'{carry_over,used_usd_micros}')::bigint ELSE 0 END
      FROM pwq_policy.holds WHERE payer=p AND period=pwq_policy.month_start()
$$;
CREATE FUNCTION public.pwq_policy_aliases() RETURNS text[]
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
    SELECT ARRAY(SELECT DISTINCT r->>'model' FROM pwq_policy.accounts a,
       jsonb_array_elements(a.snapshot->'rates') r WHERE a.expires>now() ORDER BY 1)
$$;
CREATE FUNCTION public.pwq_policy_reserve(j uuid,t uuid,m text,ctx int,output_max int) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE a pwq_policy.accounts; ri bigint; ro bigint; hold numeric;
BEGIN
    IF ctx<=0 OR output_max<1 OR output_max>ctx THEN RETURN false; END IF;
    SELECT acct.* INTO a FROM pwq_policy.accounts acct
        JOIN public.intelligence_usage u ON u.account=acct.id
        JOIN public.intelligence_runs r ON r.id=u.run
        WHERE r.id=j AND r.lease=t AND r.status='running' AND r.location<>'workspace'
          AND NOT u.settled AND acct.expires>clock_timestamp()
          AND r.region=acct.snapshot->>'region' FOR UPDATE OF acct;
    IF NOT FOUND OR a.expires<=clock_timestamp() THEN RETURN false; END IF;
    SELECT (v->>'input')::bigint,(v->>'output')::bigint INTO ri,ro
        FROM jsonb_array_elements(a.snapshot->'rates') v WHERE v->>'model'=m;
    IF NOT FOUND THEN RETURN false; END IF;
    hold:=ceil((ctx::numeric*ri+output_max::numeric*greatest(0,ro-ri))/1000000);
    IF hold<=0 OR hold+pwq_policy.spent(a.id,a.snapshot)>(a.snapshot#>>'{allowances,models.monthly_usd_micros}')::bigint
       THEN RETURN false; END IF;
    INSERT INTO pwq_policy.holds(lease,job,payer,period,model,context_size,max_output,rate_in,rate_out,reserved)
       VALUES(t,j,a.id,pwq_policy.month_start(),m,ctx,output_max,ri,ro,hold::bigint) ON CONFLICT DO NOTHING;
    RETURN FOUND;
END $$;
CREATE FUNCTION public.pwq_policy_settle(j uuid,t uuid,m text,i int,o int) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
    UPDATE pwq_policy.holds SET charged=ceil((i::numeric*rate_in+o::numeric*rate_out)/1000000)::bigint
        WHERE job=j AND lease=t AND model=m AND charged IS NULL
          AND i>=0 AND o BETWEEN 0 AND max_output AND i::bigint+o BETWEEN 1 AND context_size;
    RETURN FOUND;
END $$;

CREATE FUNCTION public.pwq_policy_summary(p uuid) RETURNS jsonb
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
    WITH account AS (
      SELECT *,CASE WHEN expires>now() THEN snapshot END AS active FROM pwq_policy.accounts WHERE id=p
    )
    SELECT jsonb_build_object(
        'tier',active->>'tier',
        'storage',jsonb_build_object('used_bytes',bytes+coalesce((snapshot#>>'{carry_over,storage_bytes}')::bigint,0),
             'limit_bytes',coalesce((active#>>'{allowances,storage.bytes}')::bigint,0)),
        'campaigns',jsonb_build_object('owned',owned,'limit',coalesce(active#>'{allowances,campaigns.owned}','0'::jsonb)),
        'intelligence',jsonb_build_object('monthly_bytes',coalesce((active#>>'{allowances,models.monthly_bytes}')::bigint,0),
             'used_bytes',(SELECT coalesce(sum(u.bytes),0) FROM public.intelligence_usage u
                  WHERE account=p AND period=pwq_policy.month_start()),
             'monthly_usd_micros',coalesce((active#>>'{allowances,models.monthly_usd_micros}')::bigint,0),
             'used_usd_micros',pwq_policy.spent(p,snapshot)),
        'capabilities',jsonb_build_object(
             'managed_intelligence',EXISTS(SELECT FROM public.intelligence_plans WHERE account=p AND valid_until>now()) AND active IS NOT NULL,
             'managed_foundry_relay',coalesce((active#>>'{capabilities,managed.relay}')::boolean,false),
             'campaign_wizard',true,
             'developer_api',coalesce((active#>>'{capabilities,developer.api}')::boolean,false),
             'hosted_mcp',coalesce((active#>>'{capabilities,hosted.mcp}')::boolean,false)),
        'billing',coalesce(active->'billing','{"portal":false,"plans":[]}'::jsonb))
    FROM account
$$;

CREATE TABLE pwq_policy.api_calls (
    payer uuid PRIMARY KEY REFERENCES public.users ON DELETE CASCADE,
    minute timestamptz NOT NULL,
    calls bigint NOT NULL
);
CREATE FUNCTION public.pwq_policy_allows(p uuid,feature text) RETURNS boolean
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
    SELECT EXISTS (SELECT FROM pwq_policy.accounts
       WHERE id=p AND expires>now() AND snapshot->'capabilities'->feature='true'::jsonb)
$$;
CREATE FUNCTION public.pwq_policy_mcp_call(p uuid) RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE quota bigint;
BEGIN
    SELECT (snapshot#>>'{allowances,api.calls_per_minute}')::bigint INTO quota
      FROM pwq_policy.accounts WHERE id=p AND expires>clock_timestamp()
      AND snapshot#>'{capabilities,hosted.mcp}'='true'::jsonb FOR SHARE;
    IF quota IS NULL OR quota<1 THEN RETURN false; END IF;
    INSERT INTO pwq_policy.api_calls AS c VALUES(p,date_trunc('minute',clock_timestamp()),1)
      ON CONFLICT(payer) DO UPDATE
      SET minute=excluded.minute,calls=CASE WHEN c.minute<excluded.minute THEN 1 ELSE c.calls+1 END
      WHERE c.minute<excluded.minute OR (c.minute=excluded.minute AND c.calls<quota);
    RETURN FOUND;
END $$;
CREATE FUNCTION public.pwq_policy_upload(p uuid,kind text) RETURNS bigint
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
    SELECT coalesce((SELECT (snapshot->'allowances'->>
         CASE kind WHEN 'monster' THEN 'wizard.actor_mib' WHEN 'item' THEN 'wizard.item_mib'
              WHEN 'scene' THEN 'wizard.scene_mib' END)::bigint
         FROM pwq_policy.accounts WHERE id=p AND expires>now()),0)*1048576
$$;
REVOKE ALL ON FUNCTION public.pwq_policy_reserve(uuid,uuid,text,int,int),
    public.pwq_policy_settle(uuid,uuid,text,int,int), public.pwq_policy_summary(uuid),
    public.pwq_policy_aliases(),public.pwq_policy_allows(uuid,text),
    public.pwq_policy_mcp_call(uuid), public.pwq_policy_upload(uuid,text) FROM PUBLIC;
