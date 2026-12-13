-- ============================================================================
-- Hospital Management System (HIS) - PostgreSQL 16+ Migration Script
-- Architecture: Evolutionary Modular Monolith + Fail-Closed Multi-Tenant RLS
-- Compliance: Envelope Encryption (KEK/DEK), SMART v2.2.0, PhilHealth (PH)
-- ============================================================================

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ----------------------------------------------------------------------------
-- 0. CORE TENANCY & SYSTEM ADMIN FEATURE-FLAG CONTROL PLANE (sys_admin)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.tenants (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    hospital_code   text NOT NULL UNIQUE,
    hospital_name   text NOT NULL,
    philhealth_pmcc text,                       -- PhilHealth Accreditation Number (HCI)
    kms_kek_arn     text NOT NULL,              -- Per-tenant KEK (BYOK supported)
    isolation_tier  text NOT NULL DEFAULT 'TIER1_RLS'
                    CHECK (isolation_tier IN ('TIER1_RLS', 'TIER2_SCHEMA', 'TIER3_SILO')),
    created_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.admin_module_registry (
    module_key      text PRIMARY KEY CHECK (module_key ~ '^[a-z0-9_]+(\.[a-z0-9_]+)+$'),
    display_name    text NOT NULL,
    domain_crate    text NOT NULL,
    description     text NOT NULL,
    default_mode    text NOT NULL DEFAULT 'STAGED_MOCK'
                    CHECK (default_mode IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    created_at      timestamptz NOT NULL DEFAULT now()
);

-- Seed staged PhilHealth modules (all MUST default to STAGED_MOCK)
INSERT INTO public.admin_module_registry (module_key, display_name, domain_crate, description, default_mode) VALUES
    ('philhealth.ecews',     'PhilHealth eCEWS Eligibility',   'his-admitting', 'Real-time eClaims Eligibility Web Service replacing manual PBEF', 'STAGED_MOCK'),
    ('philhealth.cf4_xml',   'PhilHealth CF4 Clinical XML',    'his-charting',  'Claim Form 4 HPI, PE, Course in Ward & MAR drug cost serialization', 'STAGED_MOCK'),
    ('philhealth.eclaims',   'PhilHealth eClaims Submission',  'his-billing',   'Encrypted eClaims submission and RA 10173/8792 cipher wrapping', 'STAGED_MOCK'),
    ('philhealth.eccsa',     'PhilHealth eCCSA Cloud Storage', 'his-billing',   'Encrypted multipart attachment & CF4 XML upload validation (ECAV_1_1 / ECAV_1_2)', 'STAGED_MOCK'),
    ('philhealth.acr_rates', 'All Case Rates (ICD-10 / RVS)',  'his-billing',   'Annex A/B 1st & 2nd Case Rate Health Facility vs. PF split', 'STAGED_MOCK'),
    ('philhealth.yakap_v2',  'PhilHealth YAKAP API 2.0',       'his-interop',   'Konsulta, GAMOT, Laboratoryo & Cancer Screening (Jan 1, 2027)', 'STAGED_MOCK')
ON CONFLICT (module_key) DO NOTHING;

CREATE TABLE IF NOT EXISTS public.tenant_feature_flags (
    flag_id         uuid NOT NULL DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    module_key      text NOT NULL REFERENCES public.admin_module_registry(module_key),
    is_enabled      boolean NOT NULL DEFAULT false,
    rollout_state   text NOT NULL DEFAULT 'STAGED_MOCK'
                    CHECK (rollout_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    endpoint_url    text,
    updated_by      text NOT NULL,
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, module_key)
);

CREATE TABLE IF NOT EXISTS public.admin_feature_flag_audit (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    module_key      text NOT NULL REFERENCES public.admin_module_registry(module_key),
    from_state      text CHECK (from_state IS NULL OR from_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    to_state        text NOT NULL CHECK (to_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    actor           text NOT NULL,
    at              timestamptz NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 1. ADMITTING & PHILHEALTH MEMBERSHIP (his-admitting)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.patient_records (
    patient_id      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    mrn             text NOT NULL,              -- Longitudinal MRN#
    wrapped_dek     bytea NOT NULL,             -- KMS-wrapped AES-256 DEK
    ciphertext_phi  bytea NOT NULL,             -- Encrypted demographics (Name, DOB, Address)
    created_at      timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, mrn)
);

CREATE TABLE IF NOT EXISTS public.encounters (
    encounter_id    uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    patient_id      uuid NOT NULL REFERENCES public.patient_records(patient_id),
    account_no      text NOT NULL,              -- Encounter-specific Account # / CSN
    ward_code       text NOT NULL,
    room_bed        text,
    attending_id    uuid,
    admitted_at     timestamptz NOT NULL DEFAULT now(),
    discharged_at   timestamptz,
    UNIQUE (tenant_id, account_no)
);

CREATE TABLE IF NOT EXISTS public.philhealth_memberships (
    membership_id   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    patient_id      uuid NOT NULL REFERENCES public.patient_records(patient_id),
    pin_2_9_1       text NOT NULL CHECK (pin_2_9_1 ~ '^\d{2}-\d{9}-\d$'),
    member_category text NOT NULL,
    employer_pen    text CHECK (employer_pen IS NULL OR employer_pen ~ '^\d{2}-\d{9}-\d$'),
    is_dependent    boolean NOT NULL DEFAULT false,
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.ecews_verifications (
    verification_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    membership_id   uuid NOT NULL REFERENCES public.philhealth_memberships(membership_id),
    is_eligible     text NOT NULL CHECK (is_eligible IN ('YES', 'NO', 'MOCK_YES')),
    tracking_ref_no text,                       -- Eliminates manual PBEF attachment when YES
    verified_at     timestamptz NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 2. CHARTING, WARDS, SHIFTS & FLOWSHEETS (his-charting)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.wards (
    ward_id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    ward_code       text NOT NULL,              -- e.g. 'MS-1', 'ICU', 'OB', 'OR'
    ward_name       text NOT NULL,
    UNIQUE (tenant_id, ward_code)
);

CREATE TABLE IF NOT EXISTS public.shift_assignments (
    shift_id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    ward_id         uuid NOT NULL REFERENCES public.wards(ward_id),
    clinician_id    uuid NOT NULL,
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    shift_duration_seconds integer NOT NULL DEFAULT 28800 CHECK (shift_duration_seconds IN (28800, 43200)),
    signed_in_at    timestamptz NOT NULL DEFAULT now(),
    shift_ends_at   timestamptz NOT NULL DEFAULT (now() + interval '8 hours'),
    signed_out_at   timestamptz
);

CREATE TABLE IF NOT EXISTS public.flowsheet_entries (
    entry_id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    sub_tab         text NOT NULL CHECK (sub_tab IN ('VITALS', 'IO', 'ASSESSMENT', 'DAILY_CARES', 'DRAINS_WOUNDS', 'IV_ASSESSMENT')),
    interval_bucket text NOT NULL,              -- '1min', '5min', '15min', '1Hr', '4Hr', '24Hr'
    macro_verified  boolean NOT NULL DEFAULT false,
    recorded_by     uuid NOT NULL,
    recorded_at     timestamptz NOT NULL DEFAULT now(),
    wrapped_dek     bytea NOT NULL,
    ciphertext_data bytea NOT NULL
);

CREATE TABLE IF NOT EXISTS public.clinical_notes (
    note_id         uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    note_type       text NOT NULL,              -- 'HPI', 'COURSE_IN_WARD', 'PROGRESS', 'DISCHARGE'
    author_id       uuid NOT NULL,
    signed_at       timestamptz,
    wrapped_dek     bytea NOT NULL,
    ciphertext_body bytea NOT NULL
);

-- ----------------------------------------------------------------------------
-- 3. ORDERS, SPECIMENS & DOUBLE-SCAN MAR (his-orders-mar)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.clinical_orders (
    order_id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    department      text NOT NULL CHECK (department IN ('PHARMACY', 'LAB', 'IMAGING', 'DIETARY', 'NURSING')),
    order_form      text,                       -- 'TABLET', 'LIQUID', 'IV', 'DIET', 'LAB'
    status          text NOT NULL DEFAULT 'PLACED',
    ordered_by      uuid NOT NULL,
    ordered_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.specimen_tracking (
    specimen_id     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    order_id        uuid NOT NULL REFERENCES public.clinical_orders(order_id),
    barcode_label   text NOT NULL,
    stage           text NOT NULL CHECK (stage IN ('ORDER_PLACED', 'SPECIMEN_COLLECTED', 'LAB_PROCESSING', 'RESULTED')),
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.mar_administrations (
    mar_id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    order_id        uuid NOT NULL REFERENCES public.clinical_orders(order_id),
    encounter_id    uuid NOT NULL REFERENCES public.encounters(encounter_id),
    wristband_scan  timestamptz NOT NULL,
    med_label_scan  timestamptz NOT NULL,
    administered_by uuid NOT NULL,
    administered_at timestamptz NOT NULL DEFAULT now(),
    unit_cost_php   numeric(12, 2) NOT NULL DEFAULT 0.00 CHECK (unit_cost_php >= 0)
);

-- ----------------------------------------------------------------------------
-- 4. SEGREGATED INVENTORY: PHARMACY VS. MEDICAL DEVICES (his-inventory)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.pharmacy_med_lots (
    lot_id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    drug_code       text NOT NULL,
    generic_name    text NOT NULL,
    dosage_form     text NOT NULL,
    qty_on_hand     integer NOT NULL DEFAULT 0 CHECK (qty_on_hand >= 0),
    expires_at      date NOT NULL,              -- Expiration alerts routed strictly to Pharmacy
    updated_at      timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.medical_devices (
    device_id       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    asset_tag_qr    text NOT NULL,              -- QR code or RFID chip scanned during room audits
    chip_serial     text NOT NULL DEFAULT '',
    device_name     text NOT NULL,
    room_code       text,
    next_service_at date NOT NULL,              -- Service alerts routed strictly to Maintenance
    UNIQUE (tenant_id, asset_tag_qr)
);

-- ----------------------------------------------------------------------------
-- 5. BILLING, DIAGNOSIS POINTER LINKING & PHILHEALTH CLAIMS (his-billing)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.billing_accounts (
    account_id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id           uuid NOT NULL REFERENCES public.tenants(id),
    encounter_id        uuid NOT NULL REFERENCES public.encounters(encounter_id),
    total_charges_cents bigint NOT NULL DEFAULT 0 CHECK (total_charges_cents >= 0),
    created_at          timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.philhealth_acr_rates (
    acr_id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    code_system     text NOT NULL CHECK (code_system IN ('ICD10', 'RVS')),
    code_value      text NOT NULL,
    case_rate_php   numeric(12, 2) NOT NULL CHECK (case_rate_php >= 0),
    facility_fee    numeric(12, 2) NOT NULL CHECK (facility_fee >= 0),
    prof_fee        numeric(12, 2) NOT NULL CHECK (prof_fee >= 0),
    CHECK (facility_fee + prof_fee = case_rate_php)
);

CREATE TABLE IF NOT EXISTS public.philhealth_claims (
    claim_id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id               uuid NOT NULL REFERENCES public.tenants(id),
    billing_account_id      uuid NOT NULL REFERENCES public.billing_accounts(account_id),
    encounter_id            uuid NOT NULL REFERENCES public.encounters(encounter_id),
    first_case_code         text,               -- ICD-10 or RVS
    second_case_code        text,
    facility_fee_cents      bigint NOT NULL DEFAULT 0 CHECK (facility_fee_cents >= 0),
    professional_fee_cents  bigint NOT NULL DEFAULT 0 CHECK (professional_fee_cents >= 0),
    cf1_status              text NOT NULL DEFAULT 'DRAFT',
    cf2_status              text NOT NULL DEFAULT 'DRAFT',
    cf4_xml_status          text NOT NULL DEFAULT 'PENDING',
    discharge_date          date,
    filing_deadline         date,               -- 60 calendar days post-discharge
    claim_status            text NOT NULL DEFAULT 'STAGED'
                            CHECK (claim_status IN ('STAGED', 'TRANSMITTED', 'RTH', 'DENIED', 'GOOD', 'PAID')),
    rollout_state           text NOT NULL DEFAULT 'STAGED_MOCK'
                            CHECK (rollout_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    receipt_ticket          text,
    cf4_ciphertext          bytea,
    cf4_wrapped_dek         bytea,
    created_at              timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.philhealth_eccsa_uploads (
    upload_id       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    claim_id        uuid NOT NULL REFERENCES public.philhealth_claims(claim_id),
    doc_type        text NOT NULL CHECK (doc_type IN ('CF4_XML', 'CSF', 'ESOA', 'OPERATIVE', 'LAB_RESULT')),
    cipher_key_id   text NOT NULL,
    cloud_dl_url    text,
    validation_code text CHECK (validation_code IS NULL OR validation_code IN ('ECAV_1_1', 'ECAV_1_2')),
    uploaded_at     timestamptz NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 6. INTEROPERABILITY, YAKAP 2.0 & MULTI-POD OAUTH TOKEN BROKER (his-interop)
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS public.philhealth_yakap_encounters (
    yakap_id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    patient_id      uuid NOT NULL REFERENCES public.patient_records(patient_id),
    service_pillar  text NOT NULL CHECK (service_pillar IN ('KONSULTA', 'GAMOT', 'LABORATORYO', 'CANCER_SCREEN')),
    pcu_txn_no      text,
    tranche_no      smallint NOT NULL DEFAULT 1 CHECK (tranche_no IN (1, 2, 3)),
    recorded_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.epic_connections (
    connection_id    uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id        uuid NOT NULL REFERENCES public.tenants(id),
    epic_environment text NOT NULL CHECK (epic_environment IN ('SANDBOX', 'NON_PROD', 'PRODUCTION')),
    iss_url          text NOT NULL,
    client_id        text NOT NULL,
    jwks_kid         text NOT NULL,
    UNIQUE (tenant_id, epic_environment, iss_url)
);

CREATE TABLE IF NOT EXISTS public.oauth_connections (
    connection_id     uuid PRIMARY KEY,
    tenant_id         uuid NOT NULL REFERENCES public.tenants(id),
    epic_conn_id      uuid REFERENCES public.epic_connections(connection_id),
    token_version     bigint NOT NULL DEFAULT 1, -- CAS fencing under SELECT ... FOR UPDATE
    expires_at        timestamptz NOT NULL,
    granted_scopes    text NOT NULL,
    ciphertext_tokens bytea NOT NULL,
    wrapped_dek       bytea NOT NULL,
    updated_at        timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS public.refresh_tokens (
    id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid NOT NULL REFERENCES public.tenants(id),
    connection_id     uuid NOT NULL REFERENCES public.oauth_connections(connection_id),
    family_id         uuid NOT NULL,
    token_hash        text UNIQUE,
    parent_hash       text,
    status            text NOT NULL CHECK (status IN ('active', 'rotated', 'revoked')),
    issued_at         timestamptz NOT NULL DEFAULT now(),
    rotated_at        timestamptz,
    family_expires_at timestamptz NOT NULL DEFAULT (now() + interval '30 days'),
    last_used_at      timestamptz
);

CREATE TABLE IF NOT EXISTS public.smart_jti_replay (
    tenant_id       uuid NOT NULL REFERENCES public.tenants(id),
    jti             text NOT NULL,
    expires_at      timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, jti)
);

-- ----------------------------------------------------------------------------
-- 7. FAIL-CLOSED ROW-LEVEL SECURITY (ENABLE + FORCE RLS ON ALL 24 TENANT TABLES)
-- ----------------------------------------------------------------------------
DO $$
DECLARE
    tbl text;
    tenant_tables text[] := ARRAY[
        'tenant_feature_flags',
        'admin_feature_flag_audit',
        'patient_records',
        'encounters',
        'philhealth_memberships',
        'ecews_verifications',
        'wards',
        'shift_assignments',
        'flowsheet_entries',
        'clinical_notes',
        'clinical_orders',
        'specimen_tracking',
        'mar_administrations',
        'pharmacy_med_lots',
        'medical_devices',
        'billing_accounts',
        'philhealth_acr_rates',
        'philhealth_claims',
        'philhealth_eccsa_uploads',
        'philhealth_yakap_encounters',
        'epic_connections',
        'oauth_connections',
        'refresh_tokens',
        'smart_jti_replay'
    ];
BEGIN
    FOREACH tbl IN ARRAY tenant_tables LOOP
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
END
$$;

-- ----------------------------------------------------------------------------
-- 8. LEAST-PRIVILEGE APPLICATION ROLE GRANTS (append-only audit log)
-- ----------------------------------------------------------------------------
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'his_app') THEN
        GRANT USAGE ON SCHEMA public TO his_app;
        GRANT SELECT, INSERT, UPDATE, DELETE ON
            public.tenants,
            public.admin_module_registry,
            public.tenant_feature_flags,
            public.admin_feature_flag_audit,
            public.patient_records,
            public.encounters,
            public.philhealth_memberships,
            public.ecews_verifications,
            public.wards,
            public.shift_assignments,
            public.flowsheet_entries,
            public.clinical_notes,
            public.clinical_orders,
            public.specimen_tracking,
            public.mar_administrations,
            public.pharmacy_med_lots,
            public.medical_devices,
            public.billing_accounts,
            public.philhealth_acr_rates,
            public.philhealth_claims,
            public.philhealth_eccsa_uploads,
            public.philhealth_yakap_encounters,
            public.epic_connections,
            public.oauth_connections,
            public.refresh_tokens,
            public.smart_jti_replay
        TO his_app;
        REVOKE UPDATE, DELETE ON public.admin_feature_flag_audit FROM his_app;
    END IF;
END
$$;
