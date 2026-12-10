//! Strata CLI orchestration library.
//!
//! The `strata` binary (`src/main.rs`) is a thin argument-parsing shell over
//! these modules so the same pipelines can be exercised by integration
//! tests in `tests/`.

pub mod calls;
pub mod concepts;
pub mod corpus;
pub mod diff;
pub mod entities;
pub mod facts;
pub mod summaries;
