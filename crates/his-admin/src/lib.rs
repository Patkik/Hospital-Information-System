#![forbid(unsafe_code)]
//! Bounded Context: System Administration & Feature-Flag Rollout (`his-admin`).
//!
//! Owns `admin_module_registry`, `tenant_feature_flags` (`STAGED_MOCK` -> `PILOT` -> `LIVE`),
//! and immutable `admin_feature_flag_audit` records. Every PhilHealth and Admin-managed
//! capability resolves its rollout state through this module before external calls.

pub mod domain;
pub mod infrastructure;
pub mod web;
