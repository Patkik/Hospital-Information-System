#![forbid(unsafe_code)]
//! Shared Kernel (`his-core`): fail-closed PostgreSQL `TenantTx`, per-tenant
//! KEK/DEK envelope encryption, and single-flight SMART OAuth token broker.

pub mod domain;
pub mod infrastructure;
