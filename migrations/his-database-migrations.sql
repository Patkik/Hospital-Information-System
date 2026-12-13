-- HIS Core Database Migrations (public schema, idempotent, fail-closed tenant_id RLS).

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- 1. Hospital Tenant Root Registry
CREATE TABLE IF NOT EXISTS public.tenants (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

-- 2. Admin Module Registry (all PhilHealth modules MUST default to STAGED_MOCK)
CREATE TABLE IF NOT EXISTS public.admin_module_registry (
    module_key text PRIMARY KEY CHECK (module_key ~ '^[a-z0-9_]+(\.[a-z0-9_]+)+$'),
    description text NOT NULL,
    default_mode text NOT NULL DEFAULT 'STAGED_MOCK'
        CHECK (default_mode IN ('STAGED_MOCK', 'PILOT', 'LIVE'))
);

INSERT INTO public.admin_module_registry (module_key, description, default_mode)
VALUES
    ('philhealth.ecews', 'PhilHealth eCEWS eligibility verification bridge', 'STAGED_MOCK'),
    ('philhealth.cf1_cf4', 'PhilHealth Claim Form 1-4 clinical summary and MAR rollup', 'STAGED_MOCK'),
    ('philhealth.eclaims', 'PhilHealth eClaims submission and RA 10173/8792 cipher wrapping', 'STAGED_MOCK'),
    ('philhealth.eccsa', 'PhilHealth eCCSA upload validation codes (ECAV_1_1 / ECAV_1_2)', 'STAGED_MOCK'),
    ('philhealth.case_rates', 'PhilHealth All Case Rates ICD-10 / RVS Facility vs PF split', 'STAGED_MOCK'),
    ('philhealth.yakap', 'PhilHealth YAKAP API 2.0 primary care benefits', 'STAGED_MOCK')
ON CONFLICT (module_key) DO NOTHING;

-- 3. Tenant-Scoped Feature Flags
CREATE TABLE IF NOT EXISTS public.tenant_feature_flags (
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    module_key text NOT NULL REFERENCES public.admin_module_registry(module_key),
    rollout_state text NOT NULL DEFAULT 'STAGED_MOCK'
        CHECK (rollout_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    updated_by text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, module_key)
);

ALTER TABLE public.tenant_feature_flags ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.tenant_feature_flags FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'tenant_feature_flags'
          AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.tenant_feature_flags
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 4. Immutable Admin Feature Flag Audit Log
CREATE TABLE IF NOT EXISTS public.admin_feature_flag_audit (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    module_key text NOT NULL REFERENCES public.admin_module_registry(module_key),
    from_state text CHECK (from_state IS NULL OR from_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    to_state text NOT NULL CHECK (to_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    actor text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.admin_feature_flag_audit ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.admin_feature_flag_audit FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'admin_feature_flag_audit'
          AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.admin_feature_flag_audit
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 5. Single-Flight SMART OAuth Connections (his-core SmartTokenBroker)
CREATE TABLE IF NOT EXISTS public.oauth_connections (
    connection_id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    token_version bigint NOT NULL DEFAULT 0,
    expires_at timestamptz NOT NULL,
    granted_scopes text NOT NULL,
    ciphertext_tokens bytea NOT NULL,
    wrapped_dek bytea NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.oauth_connections ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.oauth_connections FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'oauth_connections'
          AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.oauth_connections
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 6. OAuth Refresh Token Family Tracking (RFC 9700 reuse revocation)
CREATE TABLE IF NOT EXISTS public.refresh_tokens (
    id uuid PRIMARY KEY,
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    connection_id uuid NOT NULL REFERENCES public.oauth_connections(connection_id),
    family_id uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('active', 'rotated', 'revoked'))
);

ALTER TABLE public.refresh_tokens ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.refresh_tokens FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'refresh_tokens'
          AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.refresh_tokens
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 7. SMART Backend Services private_key_jwt jti Replay Guard
CREATE TABLE IF NOT EXISTS public.smart_jti_replay (
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    jti text NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, jti)
);

ALTER TABLE public.smart_jti_replay ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.smart_jti_replay FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public'
          AND tablename = 'smart_jti_replay'
          AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.smart_jti_replay
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 8. Patient Charts (his-admitting; passwordless MRN + encounter CSN + PhilHealth PIN)
CREATE TABLE IF NOT EXISTS public.patient_charts (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    mrn text NOT NULL,
    encounter_csn text NOT NULL,
    demographics_ciphertext bytea NOT NULL,
    demographics_wrapped_dek bytea NOT NULL,
    philhealth_pin text CHECK (philhealth_pin IS NULL OR philhealth_pin ~ '^\d{2}-\d{9}-\d$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, mrn)
);

ALTER TABLE public.patient_charts ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.patient_charts FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'patient_charts' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.patient_charts
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 9. Ward Shifts (his-charting; 8h 28800s or 12h 43200s Sign-In/Sign-Out)
CREATE TABLE IF NOT EXISTS public.ward_shifts (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    unit_slug text NOT NULL,
    clinician_user_id text NOT NULL,
    shift_duration_seconds integer NOT NULL CHECK (shift_duration_seconds IN (28800, 43200)),
    started_at timestamptz NOT NULL DEFAULT now(),
    signed_out_at timestamptz
);

ALTER TABLE public.ward_shifts ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.ward_shifts FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'ward_shifts' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.ward_shifts
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 10. Clinical Orders & MAR Entries (his-orders-mar; double-scan verified)
CREATE TABLE IF NOT EXISTS public.clinical_orders (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    patient_chart_id uuid NOT NULL REFERENCES public.patient_charts(id),
    catalog_code text NOT NULL,
    department text NOT NULL,
    status text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.clinical_orders ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.clinical_orders FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'clinical_orders' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.clinical_orders
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

CREATE TABLE IF NOT EXISTS public.mar_entries (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    order_id uuid NOT NULL REFERENCES public.clinical_orders(id),
    patient_wristband_scanned boolean NOT NULL DEFAULT false,
    medication_barcode_scanned boolean NOT NULL DEFAULT false,
    administered_by text,
    administered_at timestamptz
);

ALTER TABLE public.mar_entries ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.mar_entries FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'mar_entries' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.mar_entries
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 11. Segregated Inventory Tables (his-inventory; Pharmacy vs Medical Devices)
CREATE TABLE IF NOT EXISTS public.inventory_pharmacy_items (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    ndc_code text NOT NULL,
    lot_number text NOT NULL,
    expires_on date NOT NULL,
    quantity_on_hand integer NOT NULL CHECK (quantity_on_hand >= 0)
);

ALTER TABLE public.inventory_pharmacy_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.inventory_pharmacy_items FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'inventory_pharmacy_items' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.inventory_pharmacy_items
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

CREATE TABLE IF NOT EXISTS public.inventory_medical_devices (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    asset_tag text NOT NULL,
    chip_serial text NOT NULL,
    department text NOT NULL,
    next_maintenance_on date NOT NULL
);

ALTER TABLE public.inventory_medical_devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.inventory_medical_devices FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'inventory_medical_devices' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.inventory_medical_devices
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 12. Billing Accounts & PhilHealth Claims (his-billing; exact integer cents + STAGED_MOCK default)
CREATE TABLE IF NOT EXISTS public.billing_accounts (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    patient_chart_id uuid NOT NULL REFERENCES public.patient_charts(id),
    total_charges_cents bigint NOT NULL DEFAULT 0 CHECK (total_charges_cents >= 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.billing_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.billing_accounts FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'billing_accounts' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.billing_accounts
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

CREATE TABLE IF NOT EXISTS public.philhealth_claims (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id uuid NOT NULL REFERENCES public.tenants(id),
    billing_account_id uuid NOT NULL REFERENCES public.billing_accounts(id),
    facility_fee_cents bigint NOT NULL DEFAULT 0 CHECK (facility_fee_cents >= 0),
    professional_fee_cents bigint NOT NULL DEFAULT 0 CHECK (professional_fee_cents >= 0),
    ecews_tracking_ref text,
    eccsa_code text CHECK (eccsa_code IS NULL OR eccsa_code IN ('ECAV_1_1', 'ECAV_1_2')),
    discharge_date date NOT NULL,
    cf4_ciphertext bytea NOT NULL,
    cf4_wrapped_dek bytea NOT NULL,
    rollout_state text NOT NULL DEFAULT 'STAGED_MOCK'
        CHECK (rollout_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    created_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE public.philhealth_claims ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.philhealth_claims FORCE ROW LEVEL SECURITY;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
        WHERE schemaname = 'public' AND tablename = 'philhealth_claims' AND policyname = 'tenant_isolation'
    ) THEN
        CREATE POLICY tenant_isolation ON public.philhealth_claims
            FOR ALL
            USING (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid)
            WITH CHECK (tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid);
    END IF;
END
$$;

-- 13. Least-Privilege Application Role Grants (append-only audit log)
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'his_app') THEN
        GRANT USAGE ON SCHEMA public TO his_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON
            public.tenants,
            public.admin_module_registry,
            public.tenant_feature_flags,
            public.admin_feature_flag_audit,
            public.oauth_connections,
            public.refresh_tokens,
            public.smart_jti_replay,
            public.patient_charts,
            public.ward_shifts,
            public.clinical_orders,
            public.mar_entries,
            public.inventory_pharmacy_items,
            public.inventory_medical_devices,
            public.billing_accounts,
            public.philhealth_claims
        TO his_app;
        REVOKE UPDATE, DELETE ON public.admin_feature_flag_audit FROM his_app;
    END IF;
END
$$;
