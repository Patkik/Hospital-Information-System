-- ============================================================================
-- Hospital Management System (HIS) - PostgreSQL 16+ Migration Script
-- Architecture: Evolutionary Modular Monolith + Fail-Closed Multi-Tenant RLS
-- Compliance: Envelope Encryption (KEK/DEK), SMART v2.2.0, PhilHealth (PH)
-- ============================================================================

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ----------------------------------------------------------------------------
-- 0. CORE TENANCY & SYSTEM ADMIN FEATURE-FLAG CONTROL PLANE (sys_admin)
-- ----------------------------------------------------------------------------
CREATE TABLE tenants (
    tenant_id       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    hospital_code   TEXT NOT NULL UNIQUE,
    hospital_name   TEXT NOT NULL,
    philhealth_pmcc TEXT,                       -- PhilHealth Accreditation Number (HCI)
    kms_kek_arn     TEXT NOT NULL,              -- Per-tenant KEK (BYOK supported)
    isolation_tier  TEXT NOT NULL DEFAULT 'TIER1_RLS'
                    CHECK (isolation_tier IN ('TIER1_RLS', 'TIER2_SCHEMA', 'TIER3_SILO')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE admin_module_registry (
    module_key      TEXT PRIMARY KEY,           -- e.g. 'philhealth.ecews', 'philhealth.yakap_v2'
    display_name    TEXT NOT NULL,
    domain_crate    TEXT NOT NULL,              -- e.g. 'his-billing', 'his-interop'
    description     TEXT NOT NULL,
    default_state   TEXT NOT NULL DEFAULT 'STAGED_MOCK'
                    CHECK (default_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE tenant_feature_flags (
    flag_id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    module_key      TEXT NOT NULL REFERENCES admin_module_registry(module_key),
    rollout_state   TEXT NOT NULL DEFAULT 'STAGED_MOCK'
                    CHECK (rollout_state IN ('STAGED_MOCK', 'PILOT', 'LIVE')),
    endpoint_url    TEXT,                       -- e.g. https://ecstest.philhealth.gov.ph:7220/eden/ws/storage/upload
    updated_by      UUID NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, module_key)
);

-- Seed staged PhilHealth & future Admin-toggleable modules
INSERT INTO admin_module_registry (module_key, display_name, domain_crate, description, default_state) VALUES
    ('philhealth.ecews',     'PhilHealth eCEWS Eligibility',   'his-admitting', 'Real-time eClaims Eligibility Web Service replacing manual PBEF', 'STAGED_MOCK'),
    ('philhealth.cf4_xml',   'PhilHealth CF4 Clinical XML',    'his-charting',  'Claim Form 4 HPI, PE, Course in Ward & MAR drug cost serialization', 'STAGED_MOCK'),
    ('philhealth.eccsa',     'PhilHealth eCCSA Cloud Storage', 'his-billing',   'Encrypted multipart attachment & CF4 XML upload API', 'STAGED_MOCK'),
    ('philhealth.acr_rates', 'All Case Rates (ICD-10 / RVS)',  'his-billing',   'Annex A/B 1st & 2nd Case Rate Health Facility vs. PF split', 'STAGED_MOCK'),
    ('philhealth.yakap_v2',  'PhilHealth YAKAP API 2.0',       'his-interop',   'Konsulta, GAMOT, Laboratoryo & Cancer Screening (Jan 1, 2027)', 'STAGED_MOCK')
ON CONFLICT (module_key) DO NOTHING;

-- ----------------------------------------------------------------------------
-- 1. ADMITTING & PHILHEALTH MEMBERSHIP (his-admitting)
-- ----------------------------------------------------------------------------
CREATE TABLE patient_records (
    patient_id      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    mrn             TEXT NOT NULL,              -- Longitudinal MRN#
    wrapped_dek     BYTEA NOT NULL,             -- KMS-wrapped AES-256 DEK
    ciphertext_phi  BYTEA NOT NULL,             -- Encrypted demographics (Name, DOB, Address)
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, mrn)
);

CREATE TABLE encounters (
    encounter_id    UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    patient_id      UUID NOT NULL REFERENCES patient_records(patient_id),
    account_no      TEXT NOT NULL,              -- Encounter-specific Account # / CSN
    ward_code       TEXT NOT NULL,
    room_bed        TEXT,
    attending_id    UUID,
    admitted_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    discharged_at   TIMESTAMPTZ,
    UNIQUE (tenant_id, account_no)
);

CREATE TABLE philhealth_memberships (
    membership_id   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    patient_id      UUID NOT NULL REFERENCES patient_records(patient_id),
    pin_2_9_1       TEXT NOT NULL CHECK (pin_2_9_1 ~ '^\d{2}-\d{9}-\d$'),
    member_category TEXT NOT NULL,
    employer_pen    TEXT,
    is_dependent    BOOLEAN NOT NULL DEFAULT false,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ecews_verifications (
    verification_id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    membership_id   UUID NOT NULL REFERENCES philhealth_memberships(membership_id),
    is_eligible     TEXT NOT NULL CHECK (is_eligible IN ('YES', 'NO', 'MOCK_YES')),
    tracking_ref_no TEXT,                       -- Eliminates manual PBEF attachment when YES
    verified_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 2. CHARTING, WARDS, SHIFTS & FLOWSHEETS (his-charting)
-- ----------------------------------------------------------------------------
CREATE TABLE wards (
    ward_id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    ward_code       TEXT NOT NULL,              -- e.g. 'MS-1', 'ICU', 'OB', 'OR'
    ward_name       TEXT NOT NULL,
    UNIQUE (tenant_id, ward_code)
);

CREATE TABLE shift_assignments (
    shift_id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    ward_id         UUID NOT NULL REFERENCES wards(ward_id),
    clinician_id    UUID NOT NULL,
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    signed_in_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    shift_ends_at   TIMESTAMPTZ NOT NULL DEFAULT (now() + interval '8 hours'),
    signed_out_at   TIMESTAMPTZ
);

CREATE TABLE flowsheet_entries (
    entry_id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    sub_tab         TEXT NOT NULL CHECK (sub_tab IN ('VITALS', 'IO', 'ASSESSMENT', 'DAILY_CARES', 'DRAINS_WOUNDS', 'IV_ASSESSMENT')),
    interval_bucket TEXT NOT NULL,              -- '1min', '5min', '15min', '1Hr', '4Hr', '24Hr'
    macro_verified  BOOLEAN NOT NULL DEFAULT false,
    recorded_by     UUID NOT NULL,
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    wrapped_dek     BYTEA NOT NULL,
    ciphertext_data BYTEA NOT NULL
);

CREATE TABLE clinical_notes (
    note_id         UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    note_type       TEXT NOT NULL,              -- 'HPI', 'COURSE_IN_WARD', 'PROGRESS', 'DISCHARGE'
    author_id       UUID NOT NULL,
    signed_at       TIMESTAMPTZ,
    wrapped_dek     BYTEA NOT NULL,
    ciphertext_body BYTEA NOT NULL
);

-- ----------------------------------------------------------------------------
-- 3. ORDERS, SPECIMENS & DOUBLE-SCAN MAR (his-orders-mar)
-- ----------------------------------------------------------------------------
CREATE TABLE clinical_orders (
    order_id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    department      TEXT NOT NULL CHECK (department IN ('PHARMACY', 'LAB', 'IMAGING', 'DIETARY', 'NURSING')),
    order_form      TEXT,                       -- 'TABLET', 'LIQUID', 'IV', 'DIET', 'LAB'
    status          TEXT NOT NULL DEFAULT 'PLACED',
    ordered_by      UUID NOT NULL,
    ordered_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE specimen_tracking (
    specimen_id     UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    order_id        UUID NOT NULL REFERENCES clinical_orders(order_id),
    barcode_label   TEXT NOT NULL,
    stage           TEXT NOT NULL CHECK (stage IN ('ORDER_PLACED', 'SPECIMEN_COLLECTED', 'LAB_PROCESSING', 'RESULTED')),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE mar_administrations (
    mar_id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    order_id        UUID NOT NULL REFERENCES clinical_orders(order_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    wristband_scan  TIMESTAMPTZ NOT NULL,
    med_label_scan  TIMESTAMPTZ NOT NULL,
    administered_by UUID NOT NULL,
    administered_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    unit_cost_php   NUMERIC(12, 2) NOT NULL DEFAULT 0.00
);

-- ----------------------------------------------------------------------------
-- 4. SEGREGATED INVENTORY: PHARMACY VS. MEDICAL DEVICES (his-inventory)
-- ----------------------------------------------------------------------------
CREATE TABLE pharmacy_med_lots (
    lot_id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    drug_code       TEXT NOT NULL,
    generic_name    TEXT NOT NULL,
    dosage_form     TEXT NOT NULL,
    qty_on_hand     INTEGER NOT NULL DEFAULT 0,
    expires_at      DATE NOT NULL,              -- Expiration alerts routed strictly to Pharmacy
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE medical_devices (
    device_id       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    asset_tag_qr    TEXT NOT NULL,              -- QR code or RFID chip scanned during room audits
    device_name     TEXT NOT NULL,
    room_code       TEXT,
    next_service_at DATE NOT NULL,              -- Service alerts routed strictly to Maintenance
    UNIQUE (tenant_id, asset_tag_qr)
);

-- ----------------------------------------------------------------------------
-- 5. BILLING, DIAGNOSIS POINTER LINKING & PHILHEALTH CLAIMS (his-billing)
-- ----------------------------------------------------------------------------
CREATE TABLE philhealth_acr_rates (
    acr_id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    code_system     TEXT NOT NULL CHECK (code_system IN ('ICD10', 'RVS')),
    code_value      TEXT NOT NULL,
    case_rate_php   NUMERIC(12, 2) NOT NULL,
    facility_fee    NUMERIC(12, 2) NOT NULL,    -- Health Facility Fee share
    prof_fee        NUMERIC(12, 2) NOT NULL     -- Professional Fee share
);

CREATE TABLE philhealth_claims (
    claim_id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    encounter_id    UUID NOT NULL REFERENCES encounters(encounter_id),
    first_case_code TEXT,                       -- ICD-10 or RVS
    second_case_code TEXT,
    cf1_status      TEXT NOT NULL DEFAULT 'DRAFT',
    cf2_status      TEXT NOT NULL DEFAULT 'DRAFT',
    cf4_xml_status  TEXT NOT NULL DEFAULT 'PENDING',
    filing_deadline DATE,                       -- 60 calendar days post-discharge
    claim_status    TEXT NOT NULL DEFAULT 'STAGED'
                    CHECK (claim_status IN ('STAGED', 'TRANSMITTED', 'RTH', 'DENIED', 'GOOD', 'PAID')),
    receipt_ticket  TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE philhealth_eccsa_uploads (
    upload_id       UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    claim_id        UUID NOT NULL REFERENCES philhealth_claims(claim_id),
    doc_type        TEXT NOT NULL CHECK (doc_type IN ('CF4_XML', 'CSF', 'ESOA', 'OPERATIVE', 'LAB_RESULT')),
    cipher_key_id   TEXT NOT NULL,
    cloud_dl_url    TEXT,
    validation_code TEXT,                       -- e.g. 'ECAV_1_1', 'ECAV_1_2'
    uploaded_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE philhealth_yakap_encounters (
    yakap_id        UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    patient_id      UUID NOT NULL REFERENCES patient_records(patient_id),
    service_pillar  TEXT NOT NULL CHECK (service_pillar IN ('KONSULTA', 'GAMOT', 'LABORATORYO', 'CANCER_SCREEN')),
    pcu_txn_no      TEXT,
    tranche_no      SMALLINT NOT NULL DEFAULT 1 CHECK (tranche_no IN (1, 2, 3)),
    recorded_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 6. INTEROPERABILITY & MULTI-POD OAUTH TOKEN BROKER (his-interop)
-- ----------------------------------------------------------------------------
CREATE TABLE epic_connections (
    connection_id   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    epic_environment TEXT NOT NULL CHECK (epic_environment IN ('SANDBOX', 'NON_PROD', 'PRODUCTION')),
    iss_url         TEXT NOT NULL,
    client_id       TEXT NOT NULL,
    jwks_kid        TEXT NOT NULL,
    UNIQUE (tenant_id, epic_environment, iss_url)
);

CREATE TABLE oauth_connections (
    connection_id   UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    epic_conn_id    UUID NOT NULL REFERENCES epic_connections(connection_id),
    token_version   BIGINT NOT NULL DEFAULT 1,  -- CAS fencing under SELECT ... FOR UPDATE
    expires_at      TIMESTAMPTZ NOT NULL,
    granted_scopes  TEXT NOT NULL
);

CREATE TABLE refresh_tokens (
    token_hash      TEXT PRIMARY KEY,
    tenant_id       UUID NOT NULL REFERENCES tenants(tenant_id),
    family_id       UUID NOT NULL,
    parent_hash     TEXT,
    status          TEXT NOT NULL CHECK (status IN ('ACTIVE', 'ROTATED', 'REVOKED')),
    issued_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    rotated_at      TIMESTAMPTZ,
    family_expires_at TIMESTAMPTZ NOT NULL,
    last_used_at    TIMESTAMPTZ
);

-- ----------------------------------------------------------------------------
-- 7. FAIL-CLOSED ROW-LEVEL SECURITY (ENABLE + FORCE RLS ON ALL TENANT TABLES)
-- ----------------------------------------------------------------------------
DO $$
DECLARE
    tbl TEXT;
    tenant_tables TEXT[] := ARRAY[
        'tenant_feature_flags',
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
        'philhealth_acr_rates',
        'philhealth_claims',
        'philhealth_eccsa_uploads',
        'philhealth_yakap_encounters',
        'epic_connections',
        'oauth_connections',
        'refresh_tokens'
    ];
BEGIN
    FOREACH tbl IN ARRAY tenant_tables LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY;', tbl);
        EXECUTE format(
            'CREATE POLICY tenant_isolation_policy ON %I FOR ALL
             USING (tenant_id = NULLIF(CURRENT_SETTING(''app.current_tenant_id'', true), '''')::uuid)
             WITH CHECK (tenant_id = NULLIF(CURRENT_SETTING(''app.current_tenant_id'', true), '''')::uuid);',
            tbl
        );
    END LOOP;
END $$;
