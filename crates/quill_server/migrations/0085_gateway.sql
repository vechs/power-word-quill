-- Delegated reads are authorised on the PWQ writer, without exporting
-- device credentials, membership tables or unfiltered material bodies.
CREATE TABLE pwq_plugins.grants (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    digest bytea NOT NULL UNIQUE CHECK(octet_length(digest)=32),
    payer uuid NOT NULL, workspace uuid NOT NULL, campaign uuid NOT NULL,
    scopes text[] NOT NULL CHECK(cardinality(scopes) BETWEEN 1 AND 3 AND
        scopes <@ ARRAY['notes:read','knowledge:read','sessions:read']),
    audience text NOT NULL CHECK(audience IN ('api','mcp')),
    expires timestamptz NOT NULL DEFAULT now()+interval '1 day',
    FOREIGN KEY(workspace,campaign) REFERENCES public.campaigns ON DELETE CASCADE,
    FOREIGN KEY(workspace,payer) REFERENCES public.memberships ON DELETE CASCADE
);
CREATE INDEX grants_payer ON pwq_plugins.grants(payer,expires);
CREATE INDEX grants_scope ON pwq_plugins.grants(workspace,campaign,payer);
CREATE INDEX grants_member ON pwq_plugins.grants(workspace,payer);

CREATE FUNCTION pwq_plugins.end_delegation() RETURNS trigger
 LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
BEGIN
    IF TG_TABLE_NAME='campaigns' THEN
        DELETE FROM pwq_plugins.grants WHERE (workspace,campaign)=(OLD.workspace_id,OLD.id);
    ELSIF TG_TABLE_NAME='scopes' THEN
        -- Workspace handover can confer GM visibility without moving the
        -- campaign. Never elevate a delegate created before the handover.
        DELETE FROM pwq_plugins.grants WHERE (workspace,campaign,payer)=
            (NEW.workspace,NEW.campaign,NEW.payer) AND scopes && ARRAY['notes:read','knowledge:read'];
    ELSIF TG_TABLE_NAME='users' THEN
        DELETE FROM pwq_plugins.grants WHERE payer=NEW.id;
    ELSE
        DELETE FROM pwq_plugins.grants WHERE payer=OLD.user_id;
    END IF;
    RETURN NEW;
END $$;
REVOKE ALL ON FUNCTION pwq_plugins.end_delegation() FROM PUBLIC;
CREATE TRIGGER retire_delegates BEFORE UPDATE OF workspace_id ON public.campaigns
 FOR EACH ROW WHEN (NEW.workspace_id<>OLD.workspace_id) EXECUTE FUNCTION pwq_plugins.end_delegation();
CREATE TRIGGER retire_inherited_keys AFTER UPDATE OF payer ON pwq_policy.scopes
 FOR EACH ROW WHEN (OLD.payer<>NEW.payer) EXECUTE FUNCTION pwq_plugins.end_delegation();
CREATE TRIGGER retire_password_keys AFTER UPDATE OF password_hash ON public.users
 FOR EACH ROW WHEN (OLD.password_hash IS DISTINCT FROM NEW.password_hash) EXECUTE FUNCTION pwq_plugins.end_delegation();
CREATE TRIGGER retire_factor_keys AFTER UPDATE OF pending_until ON public.password_factors
 FOR EACH ROW WHEN (OLD.pending_until IS NOT NULL AND NEW.pending_until IS NULL) EXECUTE FUNCTION pwq_plugins.end_delegation();
CREATE TRIGGER retire_factor_keys_on_removal AFTER DELETE ON public.password_factors
 FOR EACH ROW WHEN (OLD.pending_until IS NULL) EXECUTE FUNCTION pwq_plugins.end_delegation();

-- Retain the rolling account budget across key rotations and provider
-- migration. There is no foreign key to a short-lived or revoked token.
CREATE TABLE pwq_plugins.calls (
    grant_id uuid NOT NULL, at timestamptz NOT NULL DEFAULT clock_timestamp(),
    tool text NOT NULL, payer uuid REFERENCES public.users ON DELETE CASCADE,
    event_id uuid PRIMARY KEY DEFAULT gen_random_uuid()
);
CREATE INDEX calls_window ON pwq_plugins.calls(payer,at);
CREATE FUNCTION public.pwq_policy_gateway_call(p uuid, key_id uuid, operation text, channel text)
 RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
DECLARE quota bigint; prior bigint;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended(p::text,85));
    SELECT (snapshot#>>'{allowances,api.calls_per_minute}')::bigint INTO quota
        FROM pwq_policy.accounts WHERE id=p AND expires>clock_timestamp()
        AND snapshot->'capabilities'->(CASE channel WHEN 'api' THEN 'developer.api'
            WHEN 'mcp' THEN 'hosted.mcp' END)='true'::jsonb FOR SHARE;
    IF quota IS NULL OR quota<1 THEN RETURN false; END IF;
    SELECT calls INTO prior FROM pwq_policy.api_calls WHERE payer=p
        AND minute>=date_trunc('minute',clock_timestamp());
    DELETE FROM pwq_plugins.calls WHERE payer=p AND at<=clock_timestamp()-interval '1 minute';
    IF (SELECT count(*) FROM pwq_plugins.calls WHERE payer=p)+coalesce(prior,0)>=quota
        THEN RETURN false; END IF;
    INSERT INTO pwq_plugins.calls(grant_id,tool,payer) VALUES(key_id,left(operation,80),p);
    RETURN true;
END $$;
REVOKE ALL ON FUNCTION public.pwq_policy_gateway_call(uuid,uuid,text,text) FROM PUBLIC;
CREATE OR REPLACE FUNCTION public.pwq_policy_mcp_call(p uuid) RETURNS boolean
 LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
    SELECT public.pwq_policy_gateway_call(p,'00000000-0000-0000-0000-000000000000','wizard','mcp')
$$;
CREATE FUNCTION public.pwq_policy_call_limit(p uuid) RETURNS bigint
 LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,pg_temp AS $$
    SELECT (snapshot#>>'{allowances,api.calls_per_minute}')::bigint
    FROM pwq_policy.accounts WHERE id=p AND expires>now()
$$;
REVOKE ALL ON FUNCTION public.pwq_policy_call_limit(uuid) FROM PUBLIC;
DO $$
BEGIN
 IF to_regrole('pwq_runtime') IS NOT NULL THEN
    GRANT EXECUTE ON FUNCTION public.pwq_policy_call_limit(uuid) TO pwq_runtime;
    GRANT SELECT,INSERT,DELETE,UPDATE(id) ON pwq_plugins.grants TO pwq_runtime;
    GRANT EXECUTE ON FUNCTION public.pwq_policy_gateway_call(uuid,uuid,text,text) TO pwq_runtime;
 END IF;
END $$;
