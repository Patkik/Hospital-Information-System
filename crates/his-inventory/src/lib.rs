#![forbid(unsafe_code)]
//! Bounded Context: Segregated Clinical Inventory (`his-inventory`).
//!
//! Strictly segregates Pharmacy stock (lot numbers, controlled-substance audits,
//! expiration alerts) from Medical Devices (QR/chip asset tags and preventive
//! maintenance schedules).

pub mod domain;
pub mod infrastructure;
pub mod web;
