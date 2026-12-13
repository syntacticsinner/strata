//! Core platform library for Strata.
//!
//! This crate will host the file and project models, durable identifiers,
//! graph and query services, diagnostics, and incremental analysis
//! infrastructure described in `docs/architecture/overview.md`.

pub mod build;
pub mod cache;
pub mod capabilities;
pub mod cfgexpr;
pub mod concept_file;
pub mod concept_suite;
pub mod concepts;
pub mod config;
pub mod corpus;
pub mod dataflow;
pub mod deadcode;
pub mod deps;
pub mod diagnostics;
pub mod diff;
pub mod disagree;
pub mod entity;
pub mod error;
pub mod explain;
pub mod fact_store;
pub mod findings;
pub mod graph;
pub mod ingest;
pub mod mutate;
pub mod oracles;
pub mod passes;
pub mod planted;
pub mod plugin;
pub mod profiles;
pub mod result;
pub mod sarif;
pub mod scan;
pub mod semantic_model;
pub mod summaries;
pub mod suppress;
pub mod testimpact;
pub mod variant;
pub mod vcs;
pub mod versions;
pub mod workarounds;
