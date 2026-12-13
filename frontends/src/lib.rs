//! Language frontends for Strata.
//!
//! Each module implements the tiered frontend model described in
//! `docs/architecture/frontend-model.md`. Results declare their supported
//! tier so "parsed" is never confused with "semantically understood".

pub mod c;
pub mod c_project;
pub mod callgraph;
pub mod cpp;
pub mod cpp_project;
pub mod depth;
pub mod diagnostics;
pub mod go;
pub mod go_project;
pub mod java;
pub mod java_project;
pub mod js;
pub mod js_project;
pub mod model;
pub mod project;
pub mod python;
pub mod python_project;
pub mod rust;
pub mod ts;
