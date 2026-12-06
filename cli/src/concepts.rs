//! `strata concepts`: build entity profiles from a repository and classify
//! them against the built-in concept definitions.
//!
//! This is the composition layer for roadmap item 1.8: it combines the
//! repository scanner, language frontends, and Makefile build model into
//! [`EntityProfile`]s for `strata_core::concepts`.
//!
//! Known limitations (recorded as provenance assumptions):
//! - Build-stage evidence comes only from Makefile recipe/prerequisite text;
//!   files compiled indirectly (e.g. Rust sources under `cargo build`) get no
//!   stage evidence until build-system frontends improve.
//! - Python module docstrings are extracted with a small heuristic; other
//!   docstring forms are not yet modeled.
//! - Only file and function entities are produced; modules and classes are
//!   not yet classified.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use strata_core::build::BuildModel;
use strata_core::concepts::{self, Classification, EntityKind, EntityProfile, EntityRef, Verdict};
use strata_core::fact_store::{Fact, FactStore};
use strata_core::scan::{self, Language, Repository};
use strata_frontends::model::{Comment, Symbol, SymbolKind};
use strata_frontends::{python::PythonFile, rust::RustFile};

/// Parsed inputs shared by profile construction.
pub struct ProjectContext {
    repo: Repository,
    /// Build model, if a parseable Makefile was found.
    build: Option<BuildModel>,
    /// target -> transitive dependencies (excluding itself)
    depends_on: BTreeMap<String, BTreeSet<String>>,
    /// target -> transitive dependents (excluding itself)
    required_by: BTreeMap<String, BTreeSet<String>>,
}

/// Build the project context: scan the repo and parse the Makefile if present.
pub fn load_context(root: &Path) -> io::Result<ProjectContext> {
    let repo = scan::scan_repository(root)?;
    let makefile = root.join("Makefile");
    let build = if makefile.is_file() {
        match strata_core::build::parse_makefile(&makefile) {
            Ok(model) => Some(model),
            Err(e) => {
                eprintln!("warning: could not parse {}: {e}", makefile.display());
                None
            }
        }
    } else {
        None
    };

    let (depends_on, required_by) = match &build {
        Some(model) => {
            let graph = model.dependency_graph(&BTreeMap::new());
            let mut depends_on = BTreeMap::new();
            let mut required_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            for target in model.targets.keys() {
                let mut deps: BTreeSet<String> = graph
                    .reachable_from(target)
                    .into_iter()
                    .filter(|n| n != target)
                    .collect();
                deps.remove(target);
                for dep in &deps {
                    required_by
                        .entry(dep.clone())
                        .or_default()
                        .insert(target.clone());
                }
                depends_on.insert(target.clone(), deps);
            }
            (depends_on, required_by)
        }
        None => (BTreeMap::new(), BTreeMap::new()),
    };

    Ok(ProjectContext {
        repo,
        build,
        depends_on,
        required_by,
    })
}

/// Build entity profiles for every scanned file and every function symbol
/// in parsed Rust/Python files.
pub fn build_profiles(ctx: &ProjectContext) -> Vec<EntityProfile> {
    let mut profiles = Vec::new();
    for file in &ctx.repo.files {
        let abs = file.absolute_path.clone();
        let rel = file.path.clone();
        let source = fs::read_to_string(&abs).unwrap_or_default();

        let (symbols, comments) = parse_file_symbols(&abs, file.language);
        let file_doc = file_doc(&rel, file.language, &comments, &source);
        let generated = ctx
            .build
            .as_ref()
            .map(|m| {
                m.generated_artifacts
                    .iter()
                    .any(|a| path_to_string(&a.output_path) == rel)
            })
            .unwrap_or(false);
        let entry_point = is_entry_point(file.language, &symbols, &source);
        let (stages, depends_on, required_by) = stage_evidence(ctx, &rel);

        profiles.push(EntityProfile {
            entity: EntityRef {
                kind: EntityKind::File,
                id: format!("file:{rel}"),
                name: rel.clone(),
            },
            language: Some(file.language.name().to_string()),
            doc: file_doc.clone(),
            source: source.clone(),
            symbol_kinds: symbols.iter().map(|s| s.kind.name().to_string()).collect(),
            stages: stages.clone(),
            depends_on: depends_on.clone(),
            required_by: required_by.clone(),
            generated,
            entry_point,
        });

        // Function entities for parsed languages.
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for sym in symbols.iter().filter(|s| s.kind == SymbolKind::Function) {
            let base_id = format!("function:{rel}::{}", sym.name);
            let count = seen.entry(base_id.clone()).or_insert(0);
            *count += 1;
            let id = if *count == 1 {
                base_id
            } else {
                format!("{base_id}#{}", sym.range.start_row)
            };

            let fn_doc = function_doc(&comments, sym).unwrap_or_else(|| file_doc.clone());
            let fn_source = source
                .get(sym.range.start_byte..sym.range.end_byte)
                .unwrap_or("")
                .to_string();

            profiles.push(EntityProfile {
                entity: EntityRef {
                    kind: EntityKind::Function,
                    id,
                    name: sym.name.clone(),
                },
                language: Some(file.language.name().to_string()),
                doc: fn_doc,
                source: fn_source,
                symbol_kinds: vec!["function".to_string()],
                stages: stages.clone(),
                depends_on: depends_on.clone(),
                required_by: required_by.clone(),
                generated,
                entry_point: entry_point && sym.name == "main",
            });
        }
    }
    profiles
}

/// Stage evidence for a repo-relative file path: which build targets
/// mention it (in expanded recipe or prerequisites, or as the target name
/// itself), plus transitive dependency/dependent closures.
fn stage_evidence(ctx: &ProjectContext, rel_path: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let Some(model) = &ctx.build else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let mut stages = BTreeSet::new();
    for target in model.targets.values() {
        let mut text = model
            .expanded_prerequisites(&target.name, &BTreeMap::new())
            .join(" ");
        for line in &target.recipe {
            text.push(' ');
            text.push_str(&model.expand(line));
        }
        if target.name == rel_path || text.contains(rel_path) {
            stages.insert(target.name.clone());
        }
    }
    let mut depends_on = BTreeSet::new();
    let mut required_by = BTreeSet::new();
    for stage in &stages {
        if let Some(deps) = ctx.depends_on.get(stage) {
            depends_on.extend(deps.iter().cloned());
        }
        if let Some(reqs) = ctx.required_by.get(stage) {
            required_by.extend(reqs.iter().cloned());
        }
    }
    depends_on.retain(|d| !stages.contains(d));
    required_by.retain(|r| !stages.contains(r));
    (
        stages.into_iter().collect(),
        depends_on.into_iter().collect(),
        required_by.into_iter().collect(),
    )
}

/// Parse a file with the matching frontend; returns (symbols, comments).
/// Unsupported languages yield empty results.
fn parse_file_symbols(abs: &Path, language: Language) -> (Vec<Symbol>, Vec<Comment>) {
    match language {
        Language::Rust => match RustFile::parse(abs) {
            Ok(f) => (f.symbols(), f.comments()),
            Err(_) => (Vec::new(), Vec::new()),
        },
        Language::Python => match PythonFile::parse(abs) {
            Ok(f) => (f.symbols(), f.comments()),
            Err(_) => (Vec::new(), Vec::new()),
        },
        _ => (Vec::new(), Vec::new()),
    }
}

/// Documentation text for a file entity: doc comments plus, for Python, a
/// module docstring extracted by a small heuristic.
fn file_doc(rel: &str, language: Language, comments: &[Comment], source: &str) -> String {
    let mut parts: Vec<String> = comments
        .iter()
        .filter(|c| is_doc_comment(language, &c.text))
        .map(|c| strip_comment_markers(&c.text))
        .collect();
    if language == Language::Python {
        if let Some(doc) = python_module_docstring(source) {
            parts.insert(0, doc);
        }
    }
    let _ = rel;
    parts.join("\n")
}

/// Whether a comment is documentation-style for the language.
fn is_doc_comment(language: Language, text: &str) -> bool {
    match language {
        Language::Rust => text.starts_with("///") || text.starts_with("//!"),
        Language::Python => text.starts_with('#'),
        _ => false,
    }
}

/// Strip leading comment markers for readable evidence text.
fn strip_comment_markers(text: &str) -> String {
    text.trim()
        .trim_start_matches(['#', '/', '!'])
        .trim()
        .to_string()
}

/// Documentation comments immediately preceding a symbol: the contiguous
/// block of doc comments ending on the line above the symbol's start.
fn function_doc(comments: &[Comment], sym: &Symbol) -> Option<String> {
    let start_row = sym.range.start_row;
    let mut selected: Vec<&Comment> = Vec::new();
    // Walk upward collecting contiguous comment lines directly above.
    let mut expected_end = start_row;
    let mut candidates: Vec<&Comment> = comments
        .iter()
        .filter(|c| c.range.end_row < start_row)
        .collect();
    candidates.sort_by_key(|c| c.range.end_row);
    for c in candidates.iter().rev() {
        // A comment contributes if it ends on the line just above the
        // current block (allowing the symbol's own line as the anchor).
        if c.range.end_row + 1 == expected_end {
            selected.push(c);
            expected_end = c.range.start_row;
        } else if c.range.end_row + 1 > expected_end {
            // Comment ends inside/below the expected window; skip.
            continue;
        } else {
            break;
        }
    }
    if selected.is_empty() {
        return None;
    }
    selected.reverse();
    Some(
        selected
            .iter()
            .map(|c| strip_comment_markers(&c.text))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Extract a Python module docstring (`"""..."""` or `'''...'''`) appearing
/// before the first statement. Heuristic: first triple-quoted block in the
/// file. Returns `None` when absent.
fn python_module_docstring(source: &str) -> Option<String> {
    // Find the earliest triple-quote of either kind.
    let dq = source.find("\"\"\"");
    let sq = source.find("'''");
    let (start, delim) = match (dq, sq) {
        (Some(d), Some(s)) if d <= s => (d, "\"\"\""),
        (Some(_), Some(_)) => (sq.unwrap(), "'''"),
        (Some(d), None) => (d, "\"\"\""),
        (None, Some(s)) => (s, "'''"),
        (None, None) => return None,
    };
    let rest = &source[start + delim.len()..];
    let end = rest.find(delim)?;
    let doc = rest[..end].trim();
    if doc.is_empty() {
        None
    } else {
        Some(doc.to_string())
    }
}

/// Whether a file is a pipeline entry point.
fn is_entry_point(language: Language, symbols: &[Symbol], source: &str) -> bool {
    match language {
        Language::Rust => symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Function && s.name == "main"),
        Language::Python => source.contains("__main__"),
        _ => false,
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Run classification over `root` and return all classifications.
pub fn classify_repository(root: &Path) -> io::Result<Vec<Classification>> {
    let ctx = load_context(root)?;
    let profiles = build_profiles(&ctx);
    Ok(concepts::classify(
        &concepts::builtin_definitions(),
        &profiles,
    ))
}

/// Serialize a classification's evidence detail for fact storage.
fn evidence_json(c: &Classification) -> String {
    let items = |v: &[concepts::EvidenceItem]| {
        v.iter()
            .map(|e| {
                serde_json::json!({
                    "description": e.description,
                    "matched": e.matched,
                })
            })
            .collect::<Vec<_>>()
    };
    serde_json::json!({
        "supporting": items(&c.supporting),
        "absent_supporting": items(&c.absent_supporting),
        "counterevidence": items(&c.counterevidence),
        "absent_required": items(&c.absent_required),
        "required": items(&c.required),
        "alternatives": c.alternatives,
        "supporting_hits": c.supporting_hits,
        "min_supporting": c.min_supporting,
    })
    .to_string()
}

/// Print classifications in a stable order with their evidence.
pub fn print_classifications(classifications: &[Classification]) {
    let mut sorted: Vec<&Classification> = classifications.iter().collect();
    sorted.sort_by(|a, b| {
        let rank = |v: Verdict| match v {
            Verdict::Match => 0,
            Verdict::Candidate => 1,
            Verdict::Rejected => 2,
        };
        rank(a.verdict)
            .cmp(&rank(b.verdict))
            .then_with(|| a.entity.id.cmp(&b.entity.id))
            .then_with(|| a.concept.cmp(&b.concept))
    });

    let mut counts = BTreeMap::new();
    for c in &sorted {
        *counts.entry(c.verdict.as_str()).or_insert(0usize) += 1;
    }
    println!(
        "{} classifications: {} match, {} candidate, {} rejected",
        sorted.len(),
        counts.get("match").copied().unwrap_or(0),
        counts.get("candidate").copied().unwrap_or(0),
        counts.get("rejected").copied().unwrap_or(0),
    );

    for c in sorted {
        println!(
            "[{}] {} ({}) — {} v{}",
            c.verdict.as_str(),
            c.entity.id,
            c.entity.name,
            c.concept,
            c.concept_version
        );
        for e in &c.required {
            println!(
                "    {} required: {}",
                if e.matched { "+" } else { "-" },
                e.description
            );
        }
        if !c.supporting.is_empty() {
            println!(
                "  supporting ({} of {} required):",
                c.supporting_hits, c.min_supporting
            );
            for e in &c.supporting {
                println!("    + {}", e.description);
            }
        }
        for e in &c.absent_supporting {
            println!("    - {}", e.description);
        }
        for e in &c.counterevidence {
            println!("    ! counterevidence: {}", e.description);
        }
        if !c.alternatives.is_empty() {
            println!("    alternatives: {}", c.alternatives.join(", "));
        }
    }
}

/// Store classifications as facts in the given fact store.
pub fn store_classifications(
    store: &FactStore,
    classifications: &[Classification],
) -> Result<(), rusqlite::Error> {
    for c in classifications {
        store.insert(&Fact::ConceptClassification {
            concept: c.concept.clone(),
            concept_version: c.concept_version,
            entity_kind: c.entity.kind.as_str().to_string(),
            entity_id: c.entity.id.clone(),
            entity_name: c.entity.name.clone(),
            verdict: c.verdict.as_str().to_string(),
            evidence: evidence_json(c),
            provenance: c.provenance.clone(),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/vertical-slice")
    }

    fn verdict_of<'a>(cs: &'a [Classification], entity_id: &str) -> &'a Classification {
        cs.iter()
            .find(|c| c.entity.id == entity_id)
            .unwrap_or_else(|| panic!("no classification for {entity_id}"))
    }

    #[test]
    fn classifies_fixture_entities() {
        let cs = classify_repository(&fixture()).unwrap();

        // The Rust transform function is the clearest data transformer.
        let c = verdict_of(&cs, "function:app/src/lib.rs::transform_record");
        assert_eq!(c.verdict, Verdict::Match);
        assert!(!c.supporting.is_empty());

        // The Python report script consumes the transform output.
        let c = verdict_of(&cs, "file:scripts/report.py");
        assert_eq!(c.verdict, Verdict::Match);

        // Its main function inherits file-level doc/pipeline evidence.
        let c = verdict_of(&cs, "function:scripts/report.py::main");
        assert_eq!(c.verdict, Verdict::Match);

        // Pure formatting helper: required evidence but weak support.
        let c = verdict_of(&cs, "function:app/src/format.rs::format_name");
        assert_eq!(c.verdict, Verdict::Candidate);

        // Pipeline glue and data files are rejected.
        for id in [
            "file:app/src/main.rs",
            "function:app/src/main.rs::main",
            "file:data/records.csv",
            "file:Makefile",
        ] {
            let c = verdict_of(&cs, id);
            assert_eq!(c.verdict, Verdict::Rejected, "{id} should be rejected");
        }
    }

    #[test]
    fn evidence_is_explainable() {
        let cs = classify_repository(&fixture()).unwrap();
        let c = verdict_of(&cs, "function:app/src/lib.rs::transform_record");
        // Required evidence names the matched role predicate.
        assert!(c
            .required
            .iter()
            .any(|e| e.matched && e.description.contains("transform")));
        // Absent supporting evidence is also reported.
        assert!(!c.absent_supporting.is_empty());
        // Provenance carries the concept's assumptions.
        assert!(!c.provenance.assumptions.is_empty());
        assert_eq!(c.provenance.producer, "concept-engine");
    }

    #[test]
    fn stage_evidence_links_report_to_transform() {
        let ctx = load_context(&fixture()).unwrap();
        let profiles = build_profiles(&ctx);
        let report = profiles
            .iter()
            .find(|p| p.entity.id == "file:scripts/report.py")
            .unwrap();
        assert!(report.stages.iter().any(|s| s == "report"));
        assert!(report.depends_on.iter().any(|s| s == "transform"));

        // Rust sources are not literally mentioned in recipes — documented
        // limitation, so they have no stage evidence.
        let lib = profiles
            .iter()
            .find(|p| p.entity.id == "file:app/src/lib.rs")
            .unwrap();
        assert!(lib.stages.is_empty());
    }

    #[test]
    fn python_module_docstring_is_file_doc() {
        let ctx = load_context(&fixture()).unwrap();
        let profiles = build_profiles(&ctx);
        let report = profiles
            .iter()
            .find(|p| p.entity.id == "file:scripts/report.py")
            .unwrap();
        assert!(report.doc.contains("Summarize"));
    }
}
