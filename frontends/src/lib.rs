//! Language frontends for Strata.
//!
//! Each module implements the tiered frontend model described in
//! `docs/architecture/frontend-model.md`. Results declare their supported
//! tier so "parsed" is never confused with "semantically understood".

pub mod project;
pub mod rust;
