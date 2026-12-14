-- ============================================================================
-- MIGRATION 002: Idempotent MAR Writes, Audited Nursing Handoff & Diagnosis Pointers
-- Additive fail-closed RLS extension preserving all 24 existing tenant tables.
-- ============================================================================

ALTER TABLE public.mar_administrations
    ADD COLUMN IF NOT EXISTS idempotency_key uuid;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'mar_administrations_tenant_idempotency_uq'
    ) THEN
        ALTER TABLE public.mar_administrations
            ADD CONSTRAINT mar_administrations_tenant_idempotency_uq
            UNIQUE (tenant_id, idempotency_key);
    END IF;
END
$$;

CREATE TABLE IF NOT EXISTS public.nursing_handoffs (
    handoff_id      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    author_id       uuid NOT NULL,
    shift_hours     integer NOT NULL CHECK (shift_hours IN (8, 12)),
    summary_json    jsonb NOT NULL,
    signed_at       timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.diagnosis_pointer_links (
    link_id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid NOT NULL REFERENCES public.tenants(id),
    billing_account_id  uuid NOT NULL REFERENCES public.billing_accounts(account_id),
    cpt_code            text NOT NULL,
    modifier_2digit     text CHECK (modifier_2digit IS NULL OR modifier_2digit ~ '^[A-Za-z0-9]{2}$'),
    icd10_codes         text[] NOT NULL CHECK (cardinality(icd10_codes) >= 1),
    linked_at           timestamptz NOT NULL DEFAULT now()
);

DO $$
DECLARE
    tbl text;
    new_tables text[] := ARRAY['nursing_handoffs', 'diagnosis_pointer_links'];
BEGIN
    FOREACH tbl IN ARRAY new_tables LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY;', tbl);
        IF NOT EXISTS (
            SELECT 1 FROM pg_policies
            WHERE schemaname = 'public'
              AND tablename = tbl
              AND policyname = 'tenant_isolation'
        ) THEN
            EXECUTE format(
                'CREATE POLICY tenant_isolation ON public.%I FOR ALL
                 USING (tenant_id = NULLIF(current_setting(''app.current_tenant_id'', true), '''')::uuid)
                 WITH CHECK (tenant_id = NULLIF(current_setting(''app.current_tenant_id'', true), '''')::uuid);',
                tbl
            );
        END IF;
    END LOOP;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'his_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON
            public.nursing_handoffs,
            public.diagnosis_pointer_links
        TO his_app;
    END IF;
END
$$;
