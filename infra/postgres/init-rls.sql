-- Local development PostgreSQL initialization for HIS fail-closed RLS and OpenFGA.
-- Never use superuser or BYPASSRLS roles from application services.

CREATE DATABASE openfga;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'his_app') THEN
        CREATE ROLE his_app LOGIN PASSWORD 'his_app_dev_password'
            NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
    END IF;
END
$$;

-- Fail-closed tenant context helper used by all RLS policies.
-- Returns NULL whenever app.current_tenant_id is unset or empty, denying all rows.
CREATE OR REPLACE FUNCTION public.his_current_tenant_id()
RETURNS uuid
LANGUAGE sql
STABLE
AS $$
    SELECT NULLIF(current_setting('app.current_tenant_id', true), '')::uuid;
$$;

GRANT USAGE ON SCHEMA public TO his_app;
GRANT EXECUTE ON FUNCTION public.his_current_tenant_id() TO his_app;
