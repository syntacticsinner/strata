//! `strata corpus`: inspect and validate corpus manifests (roadmap 2H/H1).
//!
//! Manifests declare the real-world projects Strata is evaluated
//! against; this command parses the file, runs structural validation,
//! and reports per-entry status. It never fetches repositories —
//! checkouts happen outside the repo at a pinned `revision`.

use std::path::{Path, PathBuf};

use strata_core::corpus::{CorpusEntry, CorpusManifest};

/// Load and validate a manifest, returning the manifest plus the
/// structural problems `CorpusManifest::validate` reports.
pub fn load_manifest(path: &Path) -> Result<(CorpusManifest, Vec<String>), String> {
    let manifest = CorpusManifest::load(path).map_err(|e| e.to_string())?;
    // Local `path` entries resolve relative to the manifest file's
    // directory; missing checkouts are reported without failing the load.
    let base = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut problems = manifest.validate();
    for (i, e) in manifest.entries.iter().enumerate() {
        if let Some(p) = &e.path {
            if !base.join(p).exists() {
                problems.push(format!(
                    "entry {} ({}): local path '{p}' does not exist",
                    i + 1,
                    e.project
                ));
            }
        }
    }
    Ok((manifest, problems))
}

/// One-line human description of where an entry's sources come from.
pub fn entry_source(e: &CorpusEntry) -> String {
    match (&e.repo, &e.path) {
        (Some(repo), _) => match e.revision.as_deref().map(str::trim) {
            Some(rev) if !rev.is_empty() => format!("{repo} @ {rev}"),
            _ => repo.clone(),
        },
        (None, Some(path)) => path.clone(),
        (None, None) => "(unresolved)".to_string(),
    }
}
