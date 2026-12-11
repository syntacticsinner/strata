//! Repository-wide build-manifest discovery and canonical
//! [`BuildProject`] diagnostics persistence (roadmap 2B/B1 + B5).
//!
//! [`discover`] lowers every recognized build manifest found by the
//! repository scanner into a [`BuildProject`] via
//! [`strata_core::build::project::lower_manifest`]; [`store_diagnostics`]
//! persists the lowerings' `diagnostics` as `diagnostic` facts so
//! unsupported/over-approximated constructs are queryable like parse
//! diagnostics.

use std::io;
use std::path::Path;

use serde_json::{json, Value};
use strata_core::build::project::{self, BuildProject};
use strata_core::config::ProjectConfig;
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::scan::FileEntry;
use strata_core::variant::Variant;

/// Provenance producer tag for build-parser diagnostic facts.
pub const DIAGNOSTICS_PRODUCER: &str = "build-model";

/// Schema name for the canonical build-model payload
/// (`docs/architecture/payload-catalog.md` `strata-build-model/1`).
pub const BUILD_MODEL_SCHEMA: &str = "strata-build-model/1";

/// The `strata-build-model/1` document wrapping a canonical
/// [`BuildProject`].
pub fn payload(project: &BuildProject) -> Value {
    json!({
        "schema": BUILD_MODEL_SCHEMA,
        "project": project,
    })
}

/// Lower every recognized build manifest among `files` into a
/// canonical [`BuildProject`]. Manifests that fail to parse warn and
/// are skipped — the same tolerance `strata build-model` applies to a
/// single manifest.
pub fn discover(files: &[FileEntry]) -> Vec<BuildProject> {
    let mut out = Vec::new();
    for f in files {
        match project::lower_manifest(&f.absolute_path) {
            Ok(Some(p)) => out.push(p),
            Ok(None) => {}
            Err(e) => eprintln!("warning: {e}"),
        }
    }
    out
}

/// Persist every [`BuildProject::diagnostics`] entry across `projects`
/// as a `diagnostic` fact (roadmap 2B/B5), replacing prior `build-model`
/// facts for the repository scope. Diagnostic `file` paths are
/// relativized to `root` when they fall inside it. Returns the number
/// of facts stored.
pub fn store_diagnostics(
    store: &FactStore,
    root: &Path,
    projects: &[BuildProject],
    variant: &Variant,
    cfg: Option<&ProjectConfig>,
) -> io::Result<usize> {
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let scope_str = scope.display().to_string();
    store
        .delete_for_source(DIAGNOSTICS_PRODUCER, &scope_str)
        .map_err(io::Error::other)?;
    let mut stored = 0usize;
    for p in projects {
        for d in &p.diagnostics {
            let mut diagnostic = d.clone();
            diagnostic.file = relativize(&scope, &d.file);
            let mut assumptions = vec![format!("lowered from build project {}", p.id)];
            if let Some(c) = cfg {
                assumptions.push(c.provenance_assumption());
            }
            let fact = Fact::Diagnostic {
                diagnostic,
                provenance: Provenance {
                    source: scope_str.clone(),
                    producer: DIAGNOSTICS_PRODUCER.to_string(),
                    configuration: None,
                    assumptions,
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            };
            store
                .insert_with_variant(&fact, variant)
                .map_err(io::Error::other)?;
            stored += 1;
        }
    }
    Ok(stored)
}

/// Repo-relative `/`-joined form of `file` when it sits under `scope`;
/// otherwise the input verbatim.
fn relativize(scope: &Path, file: &str) -> String {
    let p = Path::new(file);
    if p.is_absolute() {
        if let Ok(rel) = p.strip_prefix(scope) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    file.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::build::parse_makefile;
    use strata_core::build::project::lower_makefile;

    #[test]
    fn discover_lowers_manifests_and_skips_others() {
        let dir = std::env::temp_dir().join(format!("strata-buildmodel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Makefile"), "all:\n\t@echo hi\n").unwrap();
        fs::write(dir.join("notes.txt"), "not a manifest\n").unwrap();
        let files = vec![
            FileEntry {
                language: strata_core::scan::Language::Unknown,
                path: "Makefile".to_string(),
                absolute_path: dir.join("Makefile"),
                size_bytes: 0,
                generated: false,
            },
            FileEntry {
                language: strata_core::scan::Language::Unknown,
                path: "notes.txt".to_string(),
                absolute_path: dir.join("notes.txt"),
                size_bytes: 0,
                generated: false,
            },
        ];
        let projects = discover(&files);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].kind, project::BuildProjectKind::Make);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn payload_is_versioned_build_model_document() {
        // 2G/G2: `strata build-model --json` emits the
        // `strata-build-model/1` payload (project nested verbatim).
        let dir = std::env::temp_dir().join(format!("strata-buildpay-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let proj = lower_makefile(&model);
        let doc = payload(&proj);
        assert_eq!(doc["schema"], BUILD_MODEL_SCHEMA);
        assert_eq!(doc["project"]["kind"], "make");
        assert!(doc["project"]["targets"].is_array());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_diagnostics_replaces_on_rerun() {
        let dir = std::env::temp_dir().join(format!("strata-builddiag-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mk = dir.join("Makefile");
        fs::write(&mk, "all:\n\t@echo hi\n").unwrap();
        let model = parse_makefile(&mk).unwrap();
        let mut proj = lower_makefile(&model);
        proj.push_diagnostic("test unsupported construct", &mk);
        let store = FactStore::open(Path::new(":memory:")).unwrap();
        let variant = Variant::agnostic();
        for _ in 0..2 {
            let n = store_diagnostics(&store, &dir, &[proj.clone()], &variant, None).unwrap();
            assert_eq!(n, 1);
        }
        let facts = store.query_by_type("diagnostic").unwrap();
        assert_eq!(facts.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
