-- A managed installation supplies versioned functions in the same database.
-- Version zero preserves self-hosted policy without any external services.
CREATE FUNCTION public.pwq_entitlement_version() RETURNS integer
 LANGUAGE sql STABLE AS $$ SELECT 0 $$;

CREATE FUNCTION public.pwq_wizard_allowed(payer uuid, require_plan boolean)
 RETURNS boolean LANGUAGE plpgsql AS $$
BEGIN
 IF NOT require_plan THEN RETURN true; END IF;
 PERFORM account FROM public.intelligence_plans
  WHERE account=payer AND valid_until>clock_timestamp() FOR SHARE;
 RETURN FOUND;
END
$$;
