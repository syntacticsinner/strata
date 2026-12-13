//! `strata workarounds`: workaround/suppression archaeology over
//! stored `comment` facts (capability catalog X18 —
//! `docs/planning/capability-extensions.md`).
//!
//! `core::workarounds::scan` classifies comment text into marker
//! families (`todo`, `fixme`, `hack`, `xxx`, `suppression`) and this
//! command renders the hits grouped by kind. Comment facts are
//! produced by `strata entities --db` (and therefore `strata
//! analyze`); age/issue linkage is deferred to LT6.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::result::ResultEnvelope;
use strata_core::workarounds::{scan, MarkerKind, Workaround, KIND_LABELS};

use crate::cli_error;

/// Parsed `strata workarounds` options.
#[derive(Debug, Default)]
pub struct WorkaroundsOptions {
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
    /// Restrict hits to one marker kind (`todo`, `fixme`, `hack`,
    /// `xxx`, `suppression`).
    pub kind: Option<MarkerKind>,
    /// Restrict hits to comments attributed to entities whose
    /// qualified name contains this substring (case-insensitive).
    pub entity: Option<String>,
}

/// First line of comment text, trimmed and truncated for display.
fn snippet(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    const MAX: usize = 100;
    if line.chars().count() > MAX {
        let cut: String = line.chars().take(MAX).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    }
}

/// Run `strata workarounds <facts.db>`.
pub fn run(db_path: &str, opts: &WorkaroundsOptions, out: &mut dyn Write) -> ExitCode {
    let store = match FactStore::open(Path::new(db_path)) {
        Ok(s) => s,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error opening fact store {db_path}: {e}"),
            );
        }
    };
    let facts = match store.query_by_type("comment") {
        Ok(f) => f,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error querying comment facts: {e}"),
            );
        }
    };
    let mut hits = scan(facts);
    if let Some(kind) = opts.kind {
        hits.retain(|h| h.kind == kind);
    }
    if let Some(entity) = &opts.entity {
        let needle = entity.to_lowercase();
        hits.retain(|h| {
            h.entity
                .as_deref()
                .is_some_and(|e| e.to_lowercase().contains(&needle))
        });
    }

    let request = serde_json::json!({
        "db": db_path,
        "kind": opts.kind.map(MarkerKind::label),
        "entity": opts.entity,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "workarounds",
            request,
            serde_json::json!({ "hits": hits, "kinds": KIND_LABELS }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(out, "{} workaround marker(s) in {db_path}:", hits.len());
        for kind in [
            MarkerKind::Todo,
            MarkerKind::Fixme,
            MarkerKind::Hack,
            MarkerKind::Xxx,
            MarkerKind::Suppression,
        ] {
            let group: Vec<&Workaround> = hits.iter().filter(|h| h.kind == kind).collect();
            if group.is_empty() {
                continue;
            }
            let _ = writeln!(out, "  {} ({}):", kind.label(), group.len());
            for h in group {
                let entity = h.entity.as_deref().unwrap_or("<file>");
                let _ = writeln!(
                    out,
                    "    {}:{}:{} [{}] {}",
                    h.file_path,
                    h.row + 1,
                    h.col + 1,
                    entity,
                    snippet(&h.text)
                );
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use strata_core::fact_store::{Fact, Provenance};

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-workarounds-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    fn insert_comment(store: &FactStore, path: &str, row: usize, text: &str, entity: Option<&str>) {
        store
            .insert(&Fact::Comment {
                file_path: path.into(),
                row,
                col: 0,
                text: text.into(),
                entity: entity.map(str::to_string),
                provenance: Provenance {
                    source: path.into(),
                    producer: "strata entities".into(),
                    ..Default::default()
                },
            })
            .unwrap();
    }

    #[test]
    fn run_groups_hits_by_kind() {
        let (dir, store) = temp_store("run");
        insert_comment(&store, "a.py", 4, "# TODO: later", Some("f"));
        insert_comment(&store, "a.py", 9, "# noqa: E501", None);
        insert_comment(&store, "b.rs", 1, "// ordinary remark", Some("g"));
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &WorkaroundsOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("2 workaround marker(s)"), "{text}");
        assert!(text.contains("todo (1):"), "{text}");
        assert!(text.contains("suppression (1):"), "{text}");
        assert!(text.contains("a.py:5:1 [f]"), "{text}");
        assert!(text.contains("a.py:10:1 [<file>]"), "{text}");

        // --kind filter narrows to one family.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &WorkaroundsOptions {
                kind: Some(MarkerKind::Suppression),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 workaround marker(s)"), "{text}");
        assert!(!text.contains("todo ("), "{text}");

        // --entity filter matches qualified names case-insensitively.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &WorkaroundsOptions {
                entity: Some("F".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 workaround marker(s)"), "{text}");
        assert!(text.contains("[f]"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_store_reports_zero() {
        let (dir, _store) = temp_store("empty");
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(&db_s, &WorkaroundsOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("0 workaround marker(s)"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }
}
