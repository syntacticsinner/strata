//! Resolution of the shared analysis-artifact cache location
//! (decision: `docs/decisions/default-analysis-cache.md`, roadmap 4.1).
//!
//! Directory-scoped commands (`analyze`, `concepts`, `entities`) default
//! to `<root>/target/.strata-cache` so repeat runs reuse semantic
//! models, entity variants, CFGs, and project call graphs without
//! flags. `--cache <dir>` overrides the location, `--no-cache` (or the
//! `STRATA_NO_CACHE` environment variable) disables caching entirely,
//! and `STRATA_CACHE_DIR` overrides the default location. File-scoped
//! commands (`dataflow <file>`, `calls <file>`) keep explicit `--cache`
//! only — a single file has no obvious repository root.

use std::env;
use std::io;
use std::path::{Path, PathBuf};

use strata_core::cache::ContentCache;

/// How the cache directory was chosen.
#[derive(Debug)]
pub enum CacheDir {
    /// Explicit `--cache <dir>` (or `STRATA_CACHE_DIR`): open failures
    /// are fatal to the command.
    Explicit(PathBuf),
    /// The shared default `<root>/target/.strata-cache`: open failures
    /// degrade to running without a cache (e.g. read-only roots).
    Default(PathBuf),
    /// `--no-cache` / `STRATA_NO_CACHE`: caching disabled.
    Disabled,
}

/// Resolve the cache directory for a directory-scoped command.
///
/// Precedence: `--no-cache`/`STRATA_NO_CACHE` disables; an explicit
/// `--cache <dir>` wins over everything; `STRATA_CACHE_DIR` supplies a
/// default-location override; otherwise `<root>/target/.strata-cache`.
pub fn resolve(explicit: Option<String>, no_cache: bool, root: &Path) -> CacheDir {
    if no_cache || env::var_os("STRATA_NO_CACHE").is_some() {
        return CacheDir::Disabled;
    }
    if let Some(d) = explicit {
        return CacheDir::Explicit(PathBuf::from(d));
    }
    if let Ok(d) = env::var("STRATA_CACHE_DIR") {
        if !d.is_empty() {
            return CacheDir::Explicit(PathBuf::from(d));
        }
    }
    CacheDir::Default(root.join("target").join(".strata-cache"))
}

/// Open the resolved cache. `Explicit` open failures are returned as
/// `Err`; `Default` failures warn on stderr and degrade to `None`;
/// `Disabled` yields `None`.
pub fn open(dir: &CacheDir) -> io::Result<Option<ContentCache>> {
    match dir {
        CacheDir::Disabled => Ok(None),
        CacheDir::Explicit(p) => ContentCache::open(p).map(Some),
        CacheDir::Default(p) => match ContentCache::open(p) {
            Ok(c) => Ok(Some(c)),
            Err(e) => {
                eprintln!(
                    "warning: cannot open default cache dir {}: {e} (continuing without cache)",
                    p.display()
                );
                Ok(None)
            }
        },
    }
}

/// The filesystem path for resolutions that hand a `&str`/`String`
/// down to callees taking a cache *directory* rather than an opened
/// [`ContentCache`] (e.g. `analyze::AnalyzeOptions::cache_dir`, which
/// opens the cache itself and already degrades open failures to
/// `None`). `Disabled` yields `None`.
pub fn path(dir: &CacheDir) -> Option<PathBuf> {
    match dir {
        CacheDir::Disabled => None,
        CacheDir::Explicit(p) | CacheDir::Default(p) => Some(p.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_precedence() {
        let root = Path::new("/repo");
        // Default location.
        match resolve(None, false, root) {
            CacheDir::Default(p) => {
                assert_eq!(p, root.join("target").join(".strata-cache"))
            }
            _ => panic!("expected default"),
        }
        // --no-cache wins over everything.
        assert!(matches!(
            resolve(Some("/tmp/x".into()), true, root),
            CacheDir::Disabled
        ));
        // Explicit --cache beats the default.
        match resolve(Some("/tmp/x".into()), false, root) {
            CacheDir::Explicit(p) => assert_eq!(p, PathBuf::from("/tmp/x")),
            _ => panic!("expected explicit"),
        }
    }

    #[test]
    fn open_default_degrades_on_failure() {
        // A path under a regular file can never be created -> default
        // resolution must degrade to None, not error.
        let dir = std::env::temp_dir().join(format!("strata-cache-dir-{}", std::process::id()));
        std::fs::write(&dir, b"x").unwrap();
        let resolved = CacheDir::Default(dir.join("cache"));
        assert!(open(&resolved).unwrap().is_none());
        std::fs::remove_file(&dir).ok();
    }

    #[test]
    fn open_explicit_errors_on_failure() {
        let dir = std::env::temp_dir().join(format!("strata-cache-dir2-{}", std::process::id()));
        std::fs::write(&dir, b"x").unwrap();
        let resolved = CacheDir::Explicit(dir.join("cache"));
        assert!(open(&resolved).is_err());
        std::fs::remove_file(&dir).ok();
    }
}
