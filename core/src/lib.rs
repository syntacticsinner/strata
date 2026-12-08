//! Core platform library for Strata.
//!
//! This crate will host the file and project models, durable identifiers,
//! graph and query services, diagnostics, and incremental analysis
//! infrastructure described in `docs/architecture/overview.md`.

pub mod build;
pub mod cache;
pub mod cargo;
pub mod cfgexpr;
pub mod cmake;
pub mod concept_file;
pub mod concepts;
pub mod config;
pub mod dataflow;
pub mod diff;
pub mod fact_store;
pub mod graph;
pub mod meson;
pub mod package_json;
pub mod plugin;
pub mod scan;
pub mod semantic_model;
pub mod variant;
pub mod versions;
