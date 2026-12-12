#![forbid(unsafe_code)]
//! Bounded Context: Inpatient Clinical Charting (`his-charting`).
//!
//! Owns ward rosters, 8-hour shift Sign-In/Sign-Out lifecycle, Storyboard
//! summaries, Chart Review tabs, Flowsheets, and Documentation Macros.

pub mod domain;
pub mod infrastructure;
pub mod web;
