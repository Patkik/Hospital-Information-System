#![forbid(unsafe_code)]
//! Bounded Context: Clinical Interoperability (`his-interop`).
//!
//! Owns SMART on FHIR R4 (4.0.1) / App Launch v2.2.0 server and client primitives,
//! HL7 v2 (`ADT`, `ORM`, `ORU`, `MDM`) message bridges, CDS Hooks (single-action
//! suggestions), and FHIRcast synchronization.

pub mod domain;
pub mod infrastructure;
pub mod web;
