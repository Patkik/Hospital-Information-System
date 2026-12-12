#![forbid(unsafe_code)]
//! Backend-for-Frontend & Modular Monolith Composition Root (`his-bff`).
//!
//! Owns OAuth 2.1 + WebAuthn Passkeys session negotiation, encrypted `HttpOnly`
//! session cookies (browser JS never touches raw OAuth tokens), OpenFGA ReBAC
//! capability vector evaluation (`can_view`, `can_edit`, `can_delete`, `can_share`),
//! and single-process Axum 0.8 mounting of all clinical domain modules.

pub mod domain;
pub mod infrastructure;
pub mod web;
