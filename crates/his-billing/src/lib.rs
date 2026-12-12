#![forbid(unsafe_code)]
//! Bounded Context: Revenue Cycle & Billing (`his-billing`).
//!
//! Owns automated charge capture, Whole Account Review, and ICD-10-CM to
//! CPT/HCPCS Diagnosis Pointer Linking. All monetary amounts use exact integer
//! minor units (`MoneyCents`)—binary floats are forbidden.

pub mod domain;
pub mod infrastructure;
pub mod web;
