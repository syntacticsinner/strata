//! Strata CLI orchestration library.
//!
//! The `strata` binary (`src/main.rs`) is a thin argument-parsing shell over
//! these modules so the same pipelines can be exercised by integration
//! tests in `tests/`.

pub mod analyze;
pub mod calls;
pub mod concepts;
pub mod corpus;
pub mod diagnostics;
pub mod diff;
pub mod entities;
pub mod facts;
pub mod summaries;

use std::process::ExitCode;

use strata_core::error::{ErrorClass, ErrorEnvelope};

/// Report a command failure. When `json` output was requested, emits a
/// `strata-error/1` envelope on stderr; otherwise the plain `error:` text
/// the message already carries. Returns `ExitCode::FAILURE`.
pub fn cli_error(
    json: bool,
    code: &str,
    class: ErrorClass,
    message: impl std::fmt::Display,
) -> ExitCode {
    if json {
        eprintln!(
            "{}",
            ErrorEnvelope::new(code, class, message.to_string()).to_json_string()
        );
    } else {
        eprintln!("{message}");
    }
    ExitCode::FAILURE
}
