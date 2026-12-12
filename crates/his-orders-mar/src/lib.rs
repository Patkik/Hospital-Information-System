#![forbid(unsafe_code)]
//! Bounded Context: Clinical Orders & Medication Administration Record (`his-orders-mar`).
//!
//! Owns preset order catalogs, double-scan barcode/QR verification (patient wristband +
//! medication unit dose), MAR charting, and thermal label printing payloads.

pub mod domain;
pub mod infrastructure;
pub mod web;
