//! Strata CLI orchestration library.
//!
//! The `strata` binary (`src/main.rs`) is a thin argument-parsing shell over
//! these modules so the same pipelines can be exercised by integration
//! tests in `tests/`.

pub mod analyze;
pub mod api;
pub mod buildmodel;
pub mod bundle;
pub mod cache_dir;
pub mod calls;
pub mod clusters;
pub mod concepts;
pub mod corpus;
pub mod dataflow;
pub mod deadcode;
pub mod diagnostics;
pub mod diff;
pub mod disagree;
pub mod dossier;
pub mod entities;
pub mod eval;
pub mod explain;
pub mod facts;
pub mod findings;
pub mod impact;
pub mod ingest;
pub mod mutate;
pub mod oracles;
pub mod page;
pub mod summaries;
pub mod testimpact;
pub mod workarounds;

use std::path::Path;
use std::process::ExitCode;

use strata_core::config;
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

/// Discover the project config for `path`, printing its warnings. Returns
/// `None` (with a warning) when the config is unreadable or invalid —
/// callers then proceed unfiltered rather than failing.
pub fn discover_config(path: &Path) -> Option<config::ProjectConfig> {
    match config::ProjectConfig::discover(path) {
        Ok(c) => {
            if let Some(c) = &c {
                for w in &c.warnings {
                    eprintln!("warning: {}: {w}", c.path.display());
                }
            }
            c
        }
        Err(e) => {
            eprintln!("warning: ignoring unreadable project config: {e}");
            None
        }
    }
}

/// Whether `engine` is disabled by the project config's
/// `[analysis] enabled` list. Prints a notice and returns `true` when
/// disabled so callers can skip the engine.
pub fn engine_disabled(cfg: &Option<config::ProjectConfig>, engine: &str) -> bool {
    match cfg {
        Some(c) if !c.engine_enabled(engine) => {
            eprintln!(
                "engine '{engine}' disabled by {} ([analysis] enabled)",
                c.path.display()
            );
            true
        }
        _ => false,
    }
}

/// `engine_disabled` variant that discovers the config itself, for
/// commands whose callees perform their own config discovery (and would
/// otherwise warn twice).
pub fn engine_disabled_quiet(path: &Path, engine: &str) -> bool {
    match config::ProjectConfig::discover(path) {
        Ok(Some(c)) if !c.engine_enabled(engine) => {
            eprintln!(
                "engine '{engine}' disabled by {} ([analysis] enabled)",
                c.path.display()
            );
            true
        }
        _ => false,
    }
}
