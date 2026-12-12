#![forbid(unsafe_code)]
//! Bounded Context: Admitting & Registration (`his-admitting`).
//!
//! Owns passwordless patient chart creation, MRN# issuance, encounter Account #
//! lifecycle, and insurance/guarantor records. Cross-module consumers must use
//! this crate's public domain contracts or in-process domain events—never direct
//! SQL joins against admitting tables.

pub mod domain;
pub mod infrastructure;
pub mod web;
