//! `strata dataflow`: per-file data-flow analyses over frontend CFGs.
//!
//! Extracted from `cli/src/main.rs` (roadmap 2G/G5) so `strata analyze`
//! and integration tests can drive the same pipeline in-process. The
//! binary arm only parses arguments and delegates to [`run`].

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rayon::prelude::*;

use strata_core::build::compile_commands;
use strata_core::cache::ContentCache;
use strata_core::dataflow::{
    available_definitions, available_expressions, available_variables, branch_pruning,
    constant_propagation, constant_propagation_interprocedural, dead_stores, effect_analysis,
    error_path_analysis, induction_bounds, induction_exit_bounds, interprocedural_summaries,
    interval_analysis, liveness, maybe_null_analysis, maybe_option_none_analysis,
    maybe_result_err_analysis, null_analysis, option_none_analysis, reaching_definitions,
    result_err_analysis, taint_analysis, trip_count_bounds, uninitialized_uses, unreachable_blocks,
    unused_variables, use_def_chains,
};
use strata_core::error::ErrorClass;
use strata_core::explain::{block_ref, positional_ref, MAX_DERIVED_FROM};
use strata_core::fact_store::{Certainty, DefSite, Fact, FactStore, Provenance};
use strata_core::result::{ResultEnvelope, ResultStatus, SnapshotInfo};
use strata_core::variant::Variant;
use strata_frontends::c::cfg::{
    function_graphs_with_defines as c_graphs_with_defines,
    function_graphs_with_variants as c_graphs_with_variants, C_CFG_ASSUMPTIONS,
};
use strata_frontends::c::CFile;
use strata_frontends::cpp::cfg::{
    function_graphs_with_defines as cpp_graphs_with_defines,
    function_graphs_with_variants as cpp_graphs_with_variants, CPP_CFG_ASSUMPTIONS,
};
use strata_frontends::cpp::CppFile;
use strata_frontends::go::cfg::{
    function_graphs_with_variants as go_graphs_with_variants, GO_CFG_ASSUMPTIONS,
};
use strata_frontends::go::GoFile;
use strata_frontends::java::cfg::{
    function_graphs_with_variants as java_graphs_with_variants, JAVA_CFG_ASSUMPTIONS,
};
use strata_frontends::java::JavaFile;
use strata_frontends::js::cfg::{
    function_graphs_with_variants as js_graphs_with_variants, JS_CFG_ASSUMPTIONS,
};
use strata_frontends::js::JsFile;
use strata_frontends::python::cfg::{
    function_graphs as python_function_graphs, PYTHON_CFG_ASSUMPTIONS,
};
use strata_frontends::rust::cfg::{function_graphs_with_variants, CFG_ASSUMPTIONS};
use strata_frontends::ts::cfg::{
    function_graphs_with_variants as ts_graphs_with_variants, TS_CFG_ASSUMPTIONS,
};
use strata_frontends::{python::PythonFile, rust::RustFile, ts::TsFile};

use crate::{cli_error, discover_config, engine_disabled};

/// Parsed `strata dataflow` options, produced by the binary's argument
/// parser and consumed by [`run`].
#[derive(Debug)]
pub struct DataflowOptions {
    /// Optional fact-store path (`--db`); facts are stored when set.
    pub db_path: Option<String>,
    /// Optional content-addressed CFG cache dir (`--cache`).
    pub cache_dir: Option<String>,
    /// Analysis name (`--analysis`, default `reaching-definitions`).
    pub analysis: String,
    /// Variant tagging stored facts (`--variant`/config default).
    pub variant: Variant,
    /// Analysis profile name (`--profile` via `strata analyze`,
    /// roadmap 2D/D5) recorded in fact provenance; `None` for direct
    /// `strata dataflow` runs.
    pub profile: Option<String>,
    /// Base for relativizing `FunctionGraph::function_id` entity ids
    /// (2D/D2) so `function_summary` facts join with the
    /// repo-relative ids `entities`/`call_edge` facts carry;
    /// `None` relativizes against the current directory.
    pub entity_base: Option<PathBuf>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Clone `base` provenance with `derived_from` premise links (and a
/// truncation assumption when the premise list hit the cap).
fn provenance_with_links(base: &Provenance, links: Vec<String>, truncated: bool) -> Provenance {
    let mut p = base.clone();
    p.derived_from = links;
    if truncated {
        p.assumptions.push(format!(
            "derived_from premise links truncated at {MAX_DERIVED_FROM}"
        ));
    }
    p
}

/// `derived_from` links for a use-def chain fact: one
/// `reaching_definition` ref per recorded use, capped at
/// [`MAX_DERIVED_FROM`]. Returns `(links, truncated)`.
fn chain_premise_links(c: &strata_core::dataflow::UseDefChain) -> (Vec<String>, bool) {
    let truncated = c.uses.len() > MAX_DERIVED_FROM;
    let links = c
        .uses
        .iter()
        .take(MAX_DERIVED_FROM)
        .map(|u| {
            positional_ref(
                "reaching_definition",
                &c.function,
                &u.variable,
                u.pos.row,
                u.pos.col,
            )
        })
        .collect();
    (links, truncated)
}

/// Per-file data-flow preparation shared across analyses
/// (roadmap 4.1 lossless batching): parse + CFG lowering +
/// compile-command variant discovery happen once per file instead
/// of once per `--analysis`. `strata dataflow` runs one analysis;
/// `strata analyze --with-dataflow` and `strata eval` run many
/// against the same lowered graphs. Fact-store writes are NOT part
/// of preparation — [`compute_prepared`] collects them and
/// [`emit_file_computation`] inserts them serially (roadmap 4.1
/// B7 compute/store split).
struct Prepared {
    path: PathBuf,
    ext: Option<String>,
    graphs: Vec<(strata_core::dataflow::FunctionGraph, Variant)>,
    parse_diags: Vec<strata_core::diagnostics::Diagnostic>,
    variant: Variant,
    profile: Option<String>,
    json: bool,
    db_path: Option<String>,
    /// Final provenance assumptions: per-language CFG assumptions
    /// followed by the project-config and compile-command notes.
    assumptions: Vec<String>,
    /// Discovered project config, kept for per-analysis engine
    /// gating (`dataflow.<name>` under `[analysis] enabled`).
    config: Option<strata_core::config::ProjectConfig>,
}

/// Destination for facts computed by [`run_analysis_inner`]: either
/// collected into a vector for later serial store insertion (the
/// parallel-compute path) or discarded when no store was requested.
enum FactDestination<'a> {
    Collect(&'a mut Vec<(Fact, Variant)>),
    Sink,
}

impl FactDestination<'_> {
    /// `true` when computed facts are being collected for storage.
    fn active(&self) -> bool {
        matches!(self, Self::Collect(_))
    }

    /// Record one computed fact under its merged variant.
    fn insert(&mut self, fact: Fact, variant: Variant) {
        if let Self::Collect(v) = self {
            v.push((fact, variant));
        }
    }
}

/// One file's computed dataflow products — rendered output plus
/// ready-to-insert facts — produced without touching a `FactStore`
/// so callers can fan compute out and serialize writes (roadmap
/// 4.1 B7; mirrors `entities::FileComputation`).
pub struct FileComputation {
    /// `path.display()` — the `source` column for deletes/inserts.
    pub source: String,
    /// `--db` path for the "facts stored in" trailer.
    pub db_path: Option<String>,
    /// `--json` mode flag (error envelopes + trailer gating).
    pub json: bool,
    /// Base `--variant` tagging `dataflow.parse` diagnostic facts.
    pub variant: Variant,
    /// `dataflow.parse` diagnostic facts for this file.
    pub diagnostics: Vec<Fact>,
    /// Per-analysis computations in input order.
    pub analyses: Vec<AnalysisComputation>,
}

/// One analysis's computed products over one file.
pub struct AnalysisComputation {
    /// Analysis name — also the fact `producer` for replace-on-rerun.
    pub analysis: String,
    /// Exit code the serial path would return (`SUCCESS` for every
    /// validated analysis; defensive failures stay visible).
    pub code: ExitCode,
    /// `false` when the `dataflow.<name>` engine gate skipped the
    /// pass — no output, facts, or store delete (matches the serial
    /// path's early return).
    pub ran: bool,
    /// Rendered text output, or the `strata-result/1` envelope in
    /// `--json` mode.
    pub output: String,
    /// `(fact, variant)` pairs in result order.
    pub facts: Vec<(Fact, Variant)>,
}

/// `input_digests` scope for `analyze --with-dataflow` runs (roadmap
/// 4.1 B8). `strata dataflow`/`eval` emits invalidate this scope's
/// rows for the files they rewrite (see [`emit_file_computation`]),
/// so a recorded digest always means "an analyze run last stored
/// these facts under these inputs".
pub const ANALYZE_DIGEST_SCOPE: &str = "dataflow.analyze";

/// Extensions whose CFG lowering consumes compile-command defines —
/// mirrors the `compile_defines` gate in [`prepare`].
const COMPILE_DEFINE_EXTENSIONS: &[&str] = &["c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx"];

/// Run-constant inputs folded into every per-file dataflow input
/// digest (roadmap 4.1 B8): crate version, variant, profile,
/// entity-id base, artifact cache dir, and the ordered analysis set —
/// every input outside per-file state that can change stored facts.
/// Built once per `analyze --with-dataflow`; [`file_digest`] appends
/// the per-file components (extension, compile-command defines,
/// config provenance, content hash).
pub struct DigestContext {
    /// Pre-rendered constant component, unit-separator delimited.
    constant: String,
}

impl DigestContext {
    pub fn new(
        analyses: &[String],
        variant: &Variant,
        profile: Option<&str>,
        entity_base: &Path,
        cache_dir: Option<&str>,
    ) -> Self {
        let variant_string = variant.to_canonical_string();
        let base_string = entity_base.display().to_string();
        let mut s = String::with_capacity(256);
        s.push_str("dataflow-input-v1");
        for field in [
            env!("CARGO_PKG_VERSION"),
            variant_string.as_str(),
            base_string.as_str(),
        ] {
            s.push('\x1f');
            s.push_str(field);
        }
        // Options get an explicit marker so `None` can never collide
        // with `Some("")` (e.g. `--cache ""` vs the default cache dir
        // resolve differently).
        for field in [profile, cache_dir] {
            s.push('\x1f');
            match field {
                Some(v) => {
                    s.push('1');
                    s.push('\x1f');
                    s.push_str(v);
                }
                None => s.push('0'),
            }
        }
        s.push('\x1f');
        s.push_str(&analyses.len().to_string());
        for a in analyses {
            s.push('\x1f');
            s.push_str(a);
        }
        Self { constant: s }
    }
}

/// One file's dataflow input digest plus the `source` string its
/// facts are stored under (roadmap 4.1 B8).
pub struct FileDigest {
    /// `path.display()` — identical to [`FileComputation::source`].
    pub source: String,
    /// Composite digest over every input that can change this file's
    /// stored dataflow facts; `None` when the file could not be read —
    /// callers treat it as a forced miss so the normal compute path
    /// reports the error.
    pub digest: Option<String>,
}

/// Provenance string of the project config `path` discovers, memoized
/// per parent directory. Config discovery depends only on the
/// ancestor chain, so files sharing a directory share one result.
/// `None` covers both "no config" and discovery errors — matching
/// [`compute_file`]'s effective `cfg = None` (unfiltered, no config
/// provenance assumption).
fn config_provenance(
    path: &Path,
    memo: &std::sync::Mutex<std::collections::HashMap<PathBuf, Option<String>>>,
) -> Option<String> {
    let dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(""));
    if let Ok(m) = memo.lock() {
        if let Some(v) = m.get(&dir) {
            return v.clone();
        }
    }
    let prov = strata_core::config::ProjectConfig::discover(path)
        .ok()
        .flatten()
        .map(|c| c.provenance_assumption());
    if let Ok(mut m) = memo.lock() {
        m.insert(dir, prov.clone());
    }
    prov
}

/// Compute `path`'s dataflow input digest — the skip check
/// `analyze --with-dataflow` runs before paying for parse + CFG +
/// analyses + fact rewrites (roadmap 4.1 B8). The digest covers every
/// input [`prepare`]/[`run_analysis_inner`] can observe: content
/// bytes, extension (language → frontend + CFG assumptions),
/// compile-command defines and database path (C/C++ variants +
/// provenance), effective project-config provenance (engine gates +
/// assumption strings), and the [`DigestContext`] run constants.
/// `--cache` state is covered by `cache_dir` membership: a cache hit
/// changes only parse diagnostics (a documented cache limitation),
/// never analysis facts.
pub fn file_digest(
    path: &Path,
    ctx: &DigestContext,
    config_memo: &std::sync::Mutex<std::collections::HashMap<PathBuf, Option<String>>>,
) -> FileDigest {
    let source = path.display().to_string();
    let digest = (|| {
        let bytes = fs::read(path).ok()?;
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        // Mirrors `prepare`'s compile_defines gate: `Some` vs `None`
        // selects different graph lowering, so both the marker and
        // the effective defines + database path (which lands in
        // provenance assumptions) are folded in.
        let defines = if COMPILE_DEFINE_EXTENSIONS.contains(&ext) {
            match compile_commands::find_for_file(path) {
                Some((db, entry)) => format!(
                    "1\x1f{}\x1f{}",
                    entry
                        .defined_macros()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join(","),
                    db.display()
                ),
                None => "0".to_string(),
            }
        } else {
            "0".to_string()
        };
        let prov = config_provenance(path, config_memo).unwrap_or_default();
        let content = strata_core::config::fnv1a64(&bytes);
        Some(format!(
            "{:016x}",
            strata_core::config::fnv1a64(
                format!(
                    "{}\x1f{}\x1f{}\x1f{}\x1f{:016x}",
                    ctx.constant, ext, defines, prov, content
                )
                .as_bytes()
            )
        ))
    })();
    FileDigest { source, digest }
}

/// Parse `path`, lower its CFGs — the work `strata dataflow` used
/// to redo once per `--analysis`. `cfg` is the already-discovered
/// project config (engine gating + provenance).
fn prepare(
    path: &Path,
    opts: DataflowOptions,
    cfg: Option<strata_core::config::ProjectConfig>,
) -> Result<Prepared, ExitCode> {
    let DataflowOptions {
        db_path,
        cache_dir,
        variant,
        profile,
        entity_base,
        json,
        ..
    } = opts;
    let ext = path.extension().and_then(|e| e.to_str());

    // Compile-command-driven preprocessor variants (C/C++):
    // discover the file's compile_commands.json entry and
    // evaluate #ifdef/defined() conditions against its -D/-U
    // defines (decision: docs/decisions/compile-command-variants.md).
    let compile_defines: Option<(std::collections::BTreeSet<String>, PathBuf)> = if matches!(
        ext,
        Some("c")
            | Some("h")
            | Some("cpp")
            | Some("cc")
            | Some("cxx")
            | Some("hpp")
            | Some("hh")
            | Some("hxx")
    ) {
        compile_commands::find_for_file(path).map(|(db, entry)| (entry.defined_macros(), db))
    } else {
        None
    };
    let assumptions: Vec<String> = match ext {
        Some("rs") => CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect(),
        Some("py") => PYTHON_CFG_ASSUMPTIONS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        Some("go") => GO_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect(),
        Some("c") | Some("h") => C_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect(),
        Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
            CPP_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect()
        }
        Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
            JS_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect()
        }
        Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
            TS_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect()
        }
        Some("java") => JAVA_CFG_ASSUMPTIONS.iter().map(|s| s.to_string()).collect(),
        _ => {
            eprintln!(
                    "error: dataflow supports .rs, .py, .go, .c, .h, .cpp, .cc, .cxx, .hpp, .hh, .hxx, .js, .ts, and .java files only"
                );
            return Err(ExitCode::FAILURE);
        }
    };

    // Optional content-addressed CFG cache (`--cache <dir>`):
    // the key covers language tag, file name, and source
    // bytes; cached entries skip parse + CFG lowering but
    // analyses still run fresh on every invocation.
    let cache = match &cache_dir {
        Some(d) => match ContentCache::open(d) {
            Ok(c) => Some(c),
            Err(e) => {
                return Err(cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening cache dir {}: {e}", d),
                ));
            }
        },
        None => None,
    };
    let cache_key = cache.as_ref().and_then(|_| {
        fs::read(path).ok().map(|bytes| {
            // Compile-command defines change the lowered
            // variants, so they are part of the cache identity.
            let mut name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if let Some((defines, _)) = &compile_defines {
                name.push_str("|defines=");
                name.push_str(&defines.iter().cloned().collect::<Vec<_>>().join(","));
            }
            ContentCache::graphs_key(ext.unwrap_or(""), &name, &bytes)
        })
    });
    let cached = cache_key
        .as_ref()
        .and_then(|k| cache.as_ref().unwrap().get_graphs(k));

    let warn_syntax = |had_error: bool| {
        if had_error {
            eprintln!("warning: {} contains syntax errors", path.display());
        }
    };
    // `parse_diags` holds structured syntax diagnostics
    // (roadmap 2E/E3). Cache hits skip re-parsing, so they
    // yield no diagnostics — a known limitation of `--cache`.
    let (mut graphs, parse_diags): (
        Vec<(strata_core::dataflow::FunctionGraph, Variant)>,
        Vec<strata_core::diagnostics::Diagnostic>,
    ) = match cached {
        Some((had_error, graphs)) => {
            warn_syntax(had_error);
            (graphs, Vec::new())
        }
        None => {
            let (graphs, had_error, diags) = match ext {
                Some("rs") => {
                    let file = match RustFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (function_graphs_with_variants(&file), he, diags)
                }
                Some("py") => {
                    let file = match PythonFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (
                        python_function_graphs(&file)
                            .into_iter()
                            .map(|graph| (graph, Variant::agnostic()))
                            .collect(),
                        he,
                        diags,
                    )
                }
                Some("go") => {
                    let file = match GoFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (go_graphs_with_variants(&file), he, diags)
                }
                Some("c") | Some("h") => {
                    let file = match CFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    let graphs = match &compile_defines {
                        Some((defines, _)) => c_graphs_with_defines(&file, defines),
                        None => c_graphs_with_variants(&file),
                    };
                    (graphs, he, diags)
                }
                Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
                    let file = match CppFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    let graphs = match &compile_defines {
                        Some((defines, _)) => cpp_graphs_with_defines(&file, defines),
                        None => cpp_graphs_with_variants(&file),
                    };
                    (graphs, he, diags)
                }
                Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
                    let file = match JsFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (js_graphs_with_variants(&file), he, diags)
                }
                Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
                    let file = match TsFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (ts_graphs_with_variants(&file), he, diags)
                }
                Some("java") => {
                    let file = match JavaFile::parse(path) {
                        Ok(f) => f,
                        Err(e) => {
                            return Err(cli_error(
                                json,
                                "io_error",
                                ErrorClass::Internal,
                                format!("error reading {}: {e}", path.display()),
                            ));
                        }
                    };
                    let he = file.has_error();
                    let diags = file.diagnostics();
                    (java_graphs_with_variants(&file), he, diags)
                }
                _ => unreachable!("extension checked above"),
            };
            warn_syntax(had_error);
            if let (Some(c), Some(k)) = (&cache, &cache_key) {
                // Best-effort: a failed write must not fail
                // the analysis.
                let _ = c.put_graphs(k, had_error, &graphs);
            }
            (graphs, diags)
        }
    };

    // Relativize `function_id` entity ids against the analysis base
    // (2D/D2): `strata analyze` passes the canonicalized repo root so
    // `function_summary` entities join with the repo-relative ids
    // `entities`/`call_edge` facts carry; direct runs relativize
    // against the current directory (paths already relative to it
    // pass through unchanged).
    if let Some(base) = entity_base.clone().or_else(|| std::env::current_dir().ok()) {
        for (g, _) in &mut graphs {
            if let Some(id) = &mut g.function_id {
                *id = strata_core::entity::relativize_entity_id(id, &base);
            }
        }
    }

    let mut all_assumptions = assumptions;
    if let Some(c) = &cfg {
        all_assumptions.push(c.provenance_assumption());
    }
    if let Some((_, db)) = &compile_defines {
        all_assumptions.push(format!(
            "compile-command defines applied from {} (first matching entry)",
            db.display()
        ));
    }

    Ok(Prepared {
        path: path.to_path_buf(),
        ext: ext.map(str::to_string),
        graphs,
        parse_diags,
        variant,
        profile,
        json,
        db_path,
        assumptions: all_assumptions,
        config: cfg,
    })
}

/// Compute all `analyses` over `path` without a fact store —
/// parse + CFG lowering once, then each analysis's rendered output
/// and `(fact, variant)` pairs collected in order (roadmap 4.1 B7
/// compute/store split). `want_facts` mirrors the old
/// `store.is_some()` guard: `false` skips fact construction
/// entirely for store-less runs. `cfg` is the already-discovered
/// project config; pass `None` to discover inside (this prints
/// config warnings, so callers that already discovered should pass
/// their result through [`compute_prepared`] instead).
pub fn compute_file(
    path: &str,
    analyses: &[String],
    opts: DataflowOptions,
    want_facts: bool,
    cfg: Option<strata_core::config::ProjectConfig>,
) -> Result<FileComputation, ExitCode> {
    let cfg = match cfg {
        Some(c) => Some(c),
        None => discover_config(Path::new(path)),
    };
    let p = prepare(Path::new(path), opts, cfg)?;
    Ok(compute_prepared(&p, analyses, want_facts))
}

/// Store-free half of [`compute_file`]: run every analysis against
/// an already-prepared file.
fn compute_prepared(p: &Prepared, analyses: &[String], want_facts: bool) -> FileComputation {
    let source = p.path.display().to_string();
    // Parse diagnostics are file-level facts under a dedicated
    // producer so any dataflow run replaces the previous set
    // regardless of --analysis (2E/E3); stored once per file here
    // rather than once per analysis.
    const DIAG_PRODUCER: &str = "dataflow.parse";
    let diagnostics = if want_facts {
        p.parse_diags
            .iter()
            .map(|d| Fact::Diagnostic {
                diagnostic: d.clone(),
                provenance: Provenance {
                    producer: DIAG_PRODUCER.to_string(),
                    certainty: Certainty::Certain,
                    source: source.clone(),
                    configuration: p
                        .profile
                        .as_ref()
                        .map(|pr| format!("analysis-profile={pr}")),
                    assumptions: p.assumptions.clone(),
                    ..Default::default()
                },
            })
            .collect()
    } else {
        Vec::new()
    };
    // Analyses are independent pure compute over the shared
    // prepared graphs — run them in parallel with an ordered
    // collect so `analyze --with-dataflow` gets files × analyses
    // tasks across the rayon pool (nested inside the caller's
    // per-file `par_iter`; same determinism contract).
    let out_analyses: Vec<AnalysisComputation> = analyses
        .par_iter()
        .map(|analysis| {
            let mut buf: Vec<u8> = Vec::new();
            let mut facts: Vec<(Fact, Variant)> = Vec::new();
            let (code, ran) = {
                let mut dest = if want_facts {
                    FactDestination::Collect(&mut facts)
                } else {
                    FactDestination::Sink
                };
                run_analysis_inner(p, analysis, &mut dest, &mut buf)
            };
            AnalysisComputation {
                analysis: analysis.clone(),
                code,
                ran,
                output: String::from_utf8_lossy(&buf).into_owned(),
                facts,
            }
        })
        .collect();
    FileComputation {
        source,
        db_path: p.db_path.clone(),
        json: p.json,
        variant: p.variant.clone(),
        diagnostics,
        analyses: out_analyses,
    }
}

/// Write one file's computed dataflow products to `out` and `store`
/// — the serial half of the compute/store split (roadmap 4.1 B7).
/// Deletes are replace-on-rerun scoped per producer+file; fact
/// inserts and rendered output stay in file/analysis/result order
/// so rowids and output are unchanged versus the serial path. One
/// call is meant to run inside a single `FactStore::transact` per
/// file. `Err` means a file-level store failure was already
/// reported — callers treat it like the old `run_many`
/// preparation failure (every analysis for the file fails).
pub fn emit_file_computation(
    store: Option<&FactStore>,
    comp: &FileComputation,
    out: &mut dyn Write,
) -> Result<Vec<ExitCode>, ExitCode> {
    let mut codes = Vec::with_capacity(comp.analyses.len());
    if let Some(s) = store {
        const DIAG_PRODUCER: &str = "dataflow.parse";
        // Any store-backed emit rewrites this file's dataflow facts,
        // so a recorded analyze input digest is stale by definition —
        // drop it (roadmap 4.1 B8). `analyze` re-records its digest
        // after a fully successful emit; `strata dataflow`/`eval`
        // runs simply leave the file uncached for the next analyze.
        if let Err(e) = s.delete_input_digest(ANALYZE_DIGEST_SCOPE, &comp.source) {
            return Err(cli_error(
                comp.json,
                "store_error",
                ErrorClass::Internal,
                format!("error clearing input digest: {e}"),
            ));
        }
        if let Err(e) = s.delete_for_source(DIAG_PRODUCER, &comp.source) {
            return Err(cli_error(
                comp.json,
                "parse_failed",
                ErrorClass::AnalysisFailed,
                format!("error invalidating prior diagnostics: {e}"),
            ));
        }
        for fact in &comp.diagnostics {
            if let Err(e) = s.insert_with_variant(fact, &comp.variant) {
                return Err(cli_error(
                    comp.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing diagnostic: {e}"),
                ));
            }
        }
    }
    for a in &comp.analyses {
        if !a.ran {
            codes.push(a.code);
            continue;
        }
        if let Some(s) = store {
            // Replace-on-rerun: drop this analysis's prior facts
            // for the file before inserting fresh ones (roadmap
            // 2.3).
            if let Err(e) = s.delete_for_source(&a.analysis, &comp.source) {
                codes.push(cli_error(
                    comp.json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error invalidating prior facts: {e}"),
                ));
                continue;
            }
            let mut insert_failed = false;
            for (fact, fact_variant) in &a.facts {
                if let Err(e) = s.insert_with_variant(fact, fact_variant) {
                    codes.push(cli_error(
                        comp.json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error storing fact: {e}"),
                    ));
                    insert_failed = true;
                    break;
                }
            }
            if insert_failed {
                continue;
            }
        }
        let _ = write!(out, "{}", a.output);
        if store.is_some() && !comp.json {
            if let Some(db) = &comp.db_path {
                let _ = writeln!(out, "facts stored in {db}");
            }
        }
        codes.push(a.code);
    }
    Ok(codes)
}

/// Run one data-flow analysis over `path`, writing human-readable
/// results to `out` and optionally storing facts. Mirrors the
/// historical inline command arm; `strata analyze` passes a sink to
/// run the same pipeline without emitting per-file output.
pub fn run(path: &str, opts: DataflowOptions, out: &mut dyn Write) -> ExitCode {
    let analysis = opts.analysis.clone();
    let json = opts.json;
    // Pass names are validated against `core::dataflow::ANALYSES` —
    // the same list `core::passes::PASSES` registers as `dataflow.*`
    // (2D/D1) — so an unknown name cannot silently fall through to
    // the default dispatch arm.
    if !strata_core::dataflow::ANALYSES.contains(&analysis.as_str()) {
        return cli_error(
            json,
            "unknown_analysis",
            ErrorClass::Usage,
            format!(
                "unknown data-flow analysis '{analysis}'; expected one of: {}",
                strata_core::dataflow::ANALYSES.join("|")
            ),
        );
    }
    let cfg = discover_config(Path::new(path));
    let engine = format!("dataflow.{analysis}");
    if engine_disabled(&cfg, &engine) {
        return ExitCode::SUCCESS;
    }
    let want_facts = opts.db_path.is_some();
    let db_path = opts.db_path.clone();
    let p = match prepare(Path::new(path), opts, cfg) {
        Ok(p) => p,
        Err(code) => return code,
    };
    let comp = compute_prepared(&p, std::slice::from_ref(&analysis), want_facts);
    let owned: FactStore;
    let store = match &db_path {
        Some(p) => match FactStore::open(Path::new(p)) {
            Ok(s) => {
                owned = s;
                Some(&owned)
            }
            Err(e) => {
                return cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {p}: {e}"),
                );
            }
        },
        None => None,
    };
    let codes = match store {
        // One transaction per file collapses the per-fact
        // autocommits into a single commit (roadmap 4.1).
        Some(s) => s
            .transact(|_| emit_file_computation(Some(s), &comp, out))
            .unwrap_or_else(|e| {
                Err(cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing facts: {e}"),
                ))
            })
            .unwrap_or_else(|code| vec![code]),
        None => emit_file_computation(None, &comp, out).unwrap_or_else(|code| vec![code]),
    };
    codes.into_iter().next().unwrap_or(ExitCode::SUCCESS)
}

/// Run several data-flow analyses over `path` sharing one parse +
/// CFG lowering (roadmap 4.1 lossless batching). `opts.analysis`
/// is ignored — `analyses` selects the pass set. `store`, when
/// given, is used instead of opening `opts.db_path`, so
/// `strata analyze` writes through its own store. Returns one exit
/// code per analysis in input order; `Err` means preparation or a
/// file-level store failure itself failed (already reported).
pub fn run_many(
    path: &str,
    analyses: &[String],
    opts: DataflowOptions,
    store: Option<&FactStore>,
    out: &mut dyn Write,
) -> Result<Vec<ExitCode>, ExitCode> {
    let json = opts.json;
    for analysis in analyses {
        if !strata_core::dataflow::ANALYSES.contains(&analysis.as_str()) {
            return Err(cli_error(
                json,
                "unknown_analysis",
                ErrorClass::Usage,
                format!(
                    "unknown data-flow analysis '{analysis}'; expected one of: {}",
                    strata_core::dataflow::ANALYSES.join("|")
                ),
            ));
        }
    }
    if analyses.is_empty() {
        return Ok(Vec::new());
    }
    let want_facts = store.is_some() || opts.db_path.is_some();
    let db_path = opts.db_path.clone();
    let comp = compute_file(path, analyses, opts, want_facts, None)?;
    let owned: FactStore;
    let s: Option<&FactStore> = match store {
        Some(s) => Some(s),
        None => match &db_path {
            Some(p) => match FactStore::open(Path::new(p)) {
                Ok(st) => {
                    owned = st;
                    Some(&owned)
                }
                Err(e) => {
                    return Err(cli_error(
                        json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error opening fact store {p}: {e}"),
                    ));
                }
            },
            None => None,
        },
    };
    match s {
        Some(st) => st
            .transact(|_| emit_file_computation(Some(st), &comp, out))
            .map_err(|e| {
                cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing facts: {e}"),
                )
            })?,
        None => emit_file_computation(None, &comp, out),
    }
}

/// Run one analysis against prepared graphs — the per-analysis half
/// of the historical [`run`] body (engine gate, provenance, dispatch,
/// output). Facts are collected into `dest` rather than inserted, so
/// callers can compute in parallel and serialize store writes;
/// replace-on-rerun deletes live in [`emit_file_computation`].
/// Returns `(exit code, ran)`: `ran` is `false` when validation or
/// the engine gate skipped the pass.
fn run_analysis_inner(
    p: &Prepared,
    analysis: &str,
    dest: &mut FactDestination,
    out: &mut dyn Write,
) -> (ExitCode, bool) {
    let json = p.json;
    // Pass names are validated against `core::dataflow::ANALYSES` —
    // the same list `core::passes::PASSES` registers as `dataflow.*`
    // (2D/D1) — so an unknown name cannot silently fall through to
    // the default dispatch arm.
    if !strata_core::dataflow::ANALYSES.contains(&analysis) {
        return (
            cli_error(
                json,
                "unknown_analysis",
                ErrorClass::Usage,
                format!(
                    "unknown data-flow analysis '{analysis}'; expected one of: {}",
                    strata_core::dataflow::ANALYSES.join("|")
                ),
            ),
            false,
        );
    }
    let pass_meta = strata_core::passes::pass(&format!("dataflow.{analysis}"));
    let engine = format!("dataflow.{analysis}");
    if engine_disabled(&p.config, &engine) {
        return (ExitCode::SUCCESS, false);
    }
    let provenance = Provenance {
        source: p.path.display().to_string(),
        producer: analysis.to_string(),
        configuration: p
            .profile
            .as_ref()
            .map(|pr| format!("analysis-profile={pr}")),
        assumptions: p.assumptions.clone(),
        certainty: Certainty::Likely,
        ..Default::default()
    };

    // Aliases keeping the dispatch body verbatim: everything below
    // reads through the prepared per-file state.
    let variant = p.variant.clone();
    let profile = &p.profile;
    let graphs = &p.graphs;
    let parse_diags = &p.parse_diags;
    let path = &p.path;
    let ext = p.ext.as_deref();

    // `--json`: collect per-function result payloads instead of
    // printing text; emitted as one document after all facts
    // are stored.
    let mut json_functions: Vec<serde_json::Value> = Vec::new();
    let mut json_total = 0usize;

    if analysis == "use-def-chains" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let chains = use_def_chains(graph);
            if chains.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": chains,
                }));
                json_total += chains.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for c in &chains {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  def '{}' at {}:{} -> {} use(s)",
                        c.definition.variable,
                        c.definition.pos.row + 1,
                        c.definition.pos.col,
                        c.uses.len()
                    );
                    for u in &c.uses {
                        let _ = writeln!(
                            out,
                            "    <- use '{}' at {}:{}",
                            u.variable,
                            u.pos.row + 1,
                            u.pos.col
                        );
                    }
                }
                if dest.active() {
                    // `use_def_chains` inverts `reaching_definitions`
                    // results — link each chain fact to the premise
                    // use-position facts it was derived from (X27
                    // remainder; links resolve when the
                    // reaching-definitions family is also stored).
                    let (links, truncated) = chain_premise_links(c);
                    let fact = Fact::UseDefChain {
                        analysis: analysis.to_string(),
                        function: c.function.clone(),
                        variable: c.definition.variable.clone(),
                        def_row: c.definition.pos.row,
                        def_col: c.definition.pos.col,
                        uses: c
                            .uses
                            .iter()
                            .map(|u| DefSite {
                                variable: u.variable.clone(),
                                row: u.pos.row,
                                col: u.pos.col,
                            })
                            .collect(),
                        provenance: provenance_with_links(&provenance, links, truncated),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} use-def chains", total);
        }
    } else if analysis == "dead-stores" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let stores = dead_stores(graph);
            if stores.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": stores,
                }));
                json_total += stores.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for d in &stores {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  dead store '{}' at {}:{}",
                        d.variable,
                        d.pos.row + 1,
                        d.pos.col
                    );
                }
                if dest.active() {
                    // A dead store's premise evidence is the
                    // use-def chain at the same definition position
                    // (the uses the definition reaches — empty for a
                    // dead store); `dead_stores` itself runs on
                    // liveness, which has no per-definition fact to
                    // link (X27 remainder).
                    let fact = Fact::DeadStore {
                        analysis: analysis.to_string(),
                        function: d.function.clone(),
                        variable: d.variable.clone(),
                        row: d.pos.row,
                        col: d.pos.col,
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "use_def_chain",
                                &d.function,
                                &d.variable,
                                d.pos.row,
                                d.pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} dead stores", total);
        }
    } else if analysis == "liveness" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let live_blocks: Vec<_> = liveness(graph)
                .into_iter()
                .filter(|b| !b.live_in.is_empty() || !b.live_out.is_empty())
                .collect();
            if live_blocks.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": live_blocks,
                }));
                json_total += live_blocks.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for b in &live_blocks {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  block {}: in {{{}}} out {{{}}}",
                        b.block,
                        b.live_in.iter().cloned().collect::<Vec<_>>().join(", "),
                        b.live_out.iter().cloned().collect::<Vec<_>>().join(", ")
                    );
                    let fmt_set = |set: &std::collections::BTreeSet<String>| {
                        set.iter().cloned().collect::<Vec<_>>().join(", ")
                    };
                    for s in &b.stmts {
                        let _ = writeln!(
                            out,
                            "    stmt {}: in {{{}}} out {{{}}}",
                            s.stmt,
                            fmt_set(&s.live_in),
                            fmt_set(&s.live_out)
                        );
                    }
                }
                if dest.active() {
                    let fact = Fact::Liveness {
                        analysis: analysis.to_string(),
                        function: graph.name.clone(),
                        block: b.block,
                        live_in: b.live_in.iter().cloned().collect(),
                        live_out: b.live_out.iter().cloned().collect(),
                        stmts: b
                            .stmts
                            .iter()
                            .map(|s| strata_core::fact_store::StmtLive {
                                stmt: s.stmt,
                                live_in: s.live_in.iter().cloned().collect(),
                                live_out: s.live_out.iter().cloned().collect(),
                            })
                            .collect(),
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} blocks with live variables", total);
        }
    } else if analysis == "available-variables" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let avail_blocks: Vec<_> = available_variables(graph)
                .into_iter()
                .filter(|b| !b.available_in.is_empty() || !b.available_out.is_empty())
                .collect();
            if avail_blocks.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": avail_blocks,
                }));
                json_total += avail_blocks.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for b in &avail_blocks {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  block {}: avail-in {{{}}} avail-out {{{}}}",
                        b.block,
                        b.available_in
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", "),
                        b.available_out
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                if dest.active() {
                    let fact = Fact::AvailableVariables {
                        analysis: analysis.to_string(),
                        function: graph.name.clone(),
                        block: b.block,
                        available_in: b.available_in.iter().cloned().collect(),
                        available_out: b.available_out.iter().cloned().collect(),
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} blocks with available variables", total);
        }
    } else if analysis == "available-definitions" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let avail_blocks: Vec<_> = available_definitions(graph)
                .into_iter()
                .filter(|b| !b.available_in.is_empty() || !b.available_out.is_empty())
                .collect();
            if avail_blocks.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": avail_blocks,
                }));
                json_total += avail_blocks.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for b in &avail_blocks {
                total += 1;
                let fmt = |sites: &[DefSite]| {
                    sites
                        .iter()
                        .map(|s| format!("{}@{}:{}", s.variable, s.row + 1, s.col))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if !json {
                    let _ = writeln!(
                        out,
                        "  block {}: avail-defs-in {{{}}} avail-defs-out {{{}}}",
                        b.block,
                        fmt(&b.available_in),
                        fmt(&b.available_out)
                    );
                }
                if dest.active() {
                    let fact = Fact::AvailableDefinitions {
                        analysis: analysis.to_string(),
                        function: graph.name.clone(),
                        block: b.block,
                        available_in: b.available_in.clone(),
                        available_out: b.available_out.clone(),
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} blocks with available definitions", total);
        }
    } else if analysis == "available-expressions" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let avail_blocks: Vec<_> = available_expressions(graph)
                .into_iter()
                .filter(|b| {
                    !b.available_in.is_empty()
                        || !b.available_out.is_empty()
                        || !b.recomputed.is_empty()
                        || !b.expr_uses.is_empty()
                })
                .collect();
            if avail_blocks.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": avail_blocks,
                }));
                json_total += avail_blocks.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for b in &avail_blocks {
                total += 1;
                let fmt = |exprs: &[strata_core::dataflow::Expr]| {
                    exprs
                        .iter()
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                if !json {
                    let _ = writeln!(
                        out,
                        "  block {}: avail-expr-in {{{}}} avail-expr-out {{{}}}",
                        b.block,
                        fmt(&b.available_in),
                        fmt(&b.available_out)
                    );
                    for r in &b.recomputed {
                        let _ = writeln!(
                            out,
                            "    recomputed '{}' at {}:{}",
                            r.expr,
                            r.row + 1,
                            r.col
                        );
                    }
                    for u in &b.expr_uses {
                        let _ = writeln!(
                            out,
                            "    expr-use '{}' at {}:{} {}",
                            u.expr,
                            u.row + 1,
                            u.col,
                            if u.available {
                                "(available)"
                            } else {
                                "(not available)"
                            }
                        );
                    }
                }
                if dest.active() {
                    let fact = Fact::AvailableExpressions {
                        analysis: analysis.to_string(),
                        function: graph.name.clone(),
                        block: b.block,
                        available_in: b.available_in.clone(),
                        available_out: b.available_out.clone(),
                        recomputed: b.recomputed.clone(),
                        expr_uses: b.expr_uses.clone(),
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} blocks with available expressions", total);
        }
    } else if analysis == "constant-propagation" {
        // Interprocedural mode (2D/D4 consumer,
        // decisions/analysis-orchestration.md §3): the `deep`/`corpus`
        // profiles seed call results from context-insensitive
        // summaries; every other profile stays intraprocedural.
        let interprocedural = matches!(profile.as_deref(), Some("deep") | Some("corpus"));
        let per_graph = if interprocedural {
            let graph_refs: Vec<&strata_core::dataflow::FunctionGraph> =
                graphs.iter().map(|(g, _)| g).collect();
            constant_propagation_interprocedural(&graph_refs)
        } else {
            graphs
                .iter()
                .map(|(g, _)| constant_propagation(g))
                .collect()
        };
        let fact_provenance = if interprocedural {
            let mut p = provenance.clone();
            p.assumptions.push(
                "interprocedural mode: call results seeded from context-insensitive constant summaries (deep/corpus profile)"
                    .to_string(),
            );
            p
        } else {
            provenance.clone()
        };
        let mut total = 0usize;
        for ((graph, graph_variant), facts) in graphs.iter().zip(per_graph) {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} = {}",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        f.value
                    );
                }
                if dest.active() {
                    let fact = Fact::ConstantPropagation {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        value: f.value.to_string(),
                        provenance: fact_provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} constant uses", total);
        }
    } else if analysis == "unused-variables" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let unused = unused_variables(graph);
            if unused.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": unused,
                }));
                json_total += unused.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for u in &unused {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  unused '{}' at {}:{}",
                        u.variable,
                        u.pos.row + 1,
                        u.pos.col
                    );
                }
                if dest.active() {
                    // Same premise shape as `dead_store`: the
                    // use-def chain at the binding position records
                    // the (empty) use set that makes the variable
                    // unused (X27 remainder).
                    let fact = Fact::UnusedVariable {
                        analysis: analysis.to_string(),
                        function: u.function.clone(),
                        variable: u.variable.clone(),
                        row: u.pos.row,
                        col: u.pos.col,
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "use_def_chain",
                                &u.function,
                                &u.variable,
                                u.pos.row,
                                u.pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} unused variables", total);
        }
    } else if analysis == "unreachable-blocks" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let unreachable = unreachable_blocks(graph);
            if unreachable.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": unreachable,
                }));
                json_total += unreachable.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for u in &unreachable {
                total += 1;
                if !json {
                    if u.variables.is_empty() {
                        let _ = writeln!(out, "  unreachable block {}", u.block);
                    } else {
                        let _ = writeln!(
                            out,
                            "  unreachable block {} ({})",
                            u.block,
                            u.variables.join(", ")
                        );
                    }
                }
                if dest.active() {
                    let fact = Fact::UnreachableBlock {
                        analysis: analysis.to_string(),
                        function: u.function.clone(),
                        block: u.block,
                        variables: u.variables.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![
                                block_ref("available_variables", &u.function, u.block),
                                block_ref("available_definitions", &u.function, u.block),
                            ],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} unreachable blocks", total);
        }
    } else if analysis == "branch-pruning" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let dead = branch_pruning(graph);
            if dead.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": dead,
                }));
                json_total += dead.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for d in &dead {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  dead branch {} -> {} (guard {:?} is false)",
                        d.from, d.to, d.guard
                    );
                }
                if dest.active() {
                    let fact = Fact::DeadBranch {
                        analysis: analysis.to_string(),
                        function: d.function.clone(),
                        from: d.from,
                        to: d.to,
                        guard: d.guard.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![block_ref("available_definitions", &d.function, d.from)],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} dead branches", total);
        }
    } else if analysis == "interval-analysis" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = interval_analysis(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} in [{}, {}]",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        f.lo.map_or("-inf".to_string(), |v| v.to_string()),
                        f.hi.map_or("+inf".to_string(), |v| v.to_string()),
                    );
                }
                if dest.active() {
                    let fact = Fact::IntervalBound {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        lo: f.lo,
                        hi: f.hi,
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} bounded interval uses", total);
        }
    } else if analysis == "induction-bounds" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = induction_bounds(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} induction-bound [{}, {}]",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        f.lo.map_or("-inf".to_string(), |v| v.to_string()),
                        f.hi.map_or("+inf".to_string(), |v| v.to_string()),
                    );
                }
                if dest.active() {
                    // Induction bounds refine the interval premise
                    // family — same `interval_bound` fact type as
                    // `interval-analysis`, distinguished by the
                    // `analysis` field.
                    let fact = Fact::IntervalBound {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        lo: f.lo,
                        hi: f.hi,
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} induction-bounded uses", total);
        }
    } else if analysis == "induction-exit" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = induction_exit_bounds(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} induction-exit-bound [{}, {}]",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        f.lo.map_or("-inf".to_string(), |v| v.to_string()),
                        f.hi.map_or("+inf".to_string(), |v| v.to_string()),
                    );
                }
                if dest.active() {
                    // Exit bounds share the `interval_bound` fact
                    // family — the `analysis` field distinguishes
                    // them from `interval-analysis`/`induction-bounds`.
                    let fact = Fact::IntervalBound {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        lo: f.lo,
                        hi: f.hi,
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} induction-exit-bounded uses", total);
        }
    } else if analysis == "trip-count" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = trip_count_bounds(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  loop '{}' at {}:{} trip-count {}{}",
                        f.variable,
                        f.pos.row + 1,
                        f.pos.col,
                        f.count,
                        if f.exact { "" } else { " (upper bound)" },
                    );
                }
                if dest.active() {
                    let fact = Fact::TripCount {
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        row: f.pos.row,
                        col: f.pos.col,
                        count: f.count,
                        exact: f.exact,
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} loop trip counts", total);
        }
    } else if analysis == "error-path" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let paths = error_path_analysis(graph);
            if paths.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": paths,
                }));
                json_total += paths.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for p in &paths {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  error edge {} -> {}: {}{}",
                        p.from,
                        p.to,
                        if p.reaches_exit {
                            "reaches exit"
                        } else {
                            "does not reach exit"
                        },
                        if p.error_only_blocks > 0 {
                            format!(" ({} error-only blocks)", p.error_only_blocks)
                        } else {
                            String::new()
                        },
                    );
                }
                if dest.active() {
                    let fact = Fact::ErrorPath {
                        analysis: analysis.to_string(),
                        function: p.function.clone(),
                        from: p.from,
                        to: p.to,
                        reaches_exit: p.reaches_exit,
                        error_only_blocks: p.error_only_blocks,
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} error-path edges", total);
        }
    } else if analysis == "taint-analysis" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = taint_analysis(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let src_desc: Vec<String> = f
                        .sources
                        .iter()
                        .map(|s| format!("'{}'@{}:{}", s.variable, s.pos.row + 1, s.pos.col))
                        .collect();
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} tainted by [{}]{}",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        src_desc.join(", "),
                        if f.truncated { ", ..." } else { "" },
                    );
                    if !f.call_context.is_empty() {
                        let _ = writeln!(out, "    call context: {}", f.call_context.join(", "));
                    }
                }
                if dest.active() {
                    // Taint/null findings refine the may-reach
                    // premise family — link each to the
                    // `reaching_definition` fact at the same use
                    // position (X27 remainder).
                    let fact = Fact::TaintedUse {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        sources: f.sources.clone(),
                        truncated: f.truncated,
                        call_context: f.call_context.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "reaching_definition",
                                &f.function,
                                &f.variable,
                                f.use_pos.row,
                                f.use_pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} tainted uses", total);
        }
    } else if analysis == "null-analysis" || analysis == "maybe-null-analysis" {
        let maybe = analysis == "maybe-null-analysis";
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = if maybe {
                maybe_null_analysis(graph)
            } else {
                null_analysis(graph)
            };
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} {}",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        if maybe {
                            "may be null"
                        } else {
                            "is definitely null"
                        },
                    );
                    if !f.call_context.is_empty() {
                        let _ = writeln!(out, "    call context: {}", f.call_context.join(", "));
                    }
                }
                if dest.active() {
                    // Null findings refine the may-reach premise
                    // family — link each to the
                    // `reaching_definition` fact at the same use
                    // position (X27 remainder).
                    let fact = Fact::NullUse {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        call_context: f.call_context.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "reaching_definition",
                                &f.function,
                                &f.variable,
                                f.use_pos.row,
                                f.use_pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(
                out,
                "{} {} uses",
                total,
                if maybe {
                    "maybe-null"
                } else {
                    "definitely-null"
                }
            );
        }
    } else if analysis == "option-none-analysis" || analysis == "maybe-option-none-analysis" {
        let maybe = analysis == "maybe-option-none-analysis";
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = if maybe {
                maybe_option_none_analysis(graph)
            } else {
                option_none_analysis(graph)
            };
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} {}",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        if maybe {
                            "may be `None`"
                        } else {
                            "is provably `None`"
                        },
                    );
                    if !f.call_context.is_empty() {
                        let _ = writeln!(out, "    call context: {}", f.call_context.join(", "));
                    }
                }
                if dest.active() {
                    // Same reaching-definition linkage as the
                    // nullness analyses (X27 remainder).
                    let fact = Fact::NoneUse {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        call_context: f.call_context.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "reaching_definition",
                                &f.function,
                                &f.variable,
                                f.use_pos.row,
                                f.use_pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(
                out,
                "{} {} uses",
                total,
                if maybe {
                    "maybe-`None`"
                } else {
                    "definitely-`None`"
                }
            );
        }
    } else if analysis == "result-err-analysis" || analysis == "maybe-result-err-analysis" {
        let maybe = analysis == "maybe-result-err-analysis";
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = if maybe {
                maybe_result_err_analysis(graph)
            } else {
                result_err_analysis(graph)
            };
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{} {}",
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                        if maybe {
                            "may be `Err`"
                        } else {
                            "is provably `Err`"
                        },
                    );
                    if !f.call_context.is_empty() {
                        let _ = writeln!(out, "    call context: {}", f.call_context.join(", "));
                    }
                }
                if dest.active() {
                    // Same reaching-definition linkage as the
                    // nullness analyses (X27 remainder).
                    let fact = Fact::ErrUse {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        call_context: f.call_context.clone(),
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "reaching_definition",
                                &f.function,
                                &f.variable,
                                f.use_pos.row,
                                f.use_pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(
                out,
                "{} {} uses",
                total,
                if maybe {
                    "maybe-`Err`"
                } else {
                    "definitely-`Err`"
                }
            );
        }
    } else if analysis == "uninitialized-uses" {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let facts = uninitialized_uses(graph);
            if facts.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": facts,
                }));
                json_total += facts.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for f in &facts {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  {} '{}' at {}:{}",
                        if f.definite {
                            "uninitialized"
                        } else {
                            "possibly uninitialized"
                        },
                        f.variable,
                        f.use_pos.row + 1,
                        f.use_pos.col,
                    );
                }
                if dest.active() {
                    // `uninitialized_uses` consumes
                    // `reaching_definitions` results — link each
                    // finding to the premise use-position fact (X27
                    // remainder).
                    let fact = Fact::UninitializedUse {
                        analysis: analysis.to_string(),
                        function: f.function.clone(),
                        variable: f.variable.clone(),
                        use_row: f.use_pos.row,
                        use_col: f.use_pos.col,
                        definite: f.definite,
                        provenance: provenance_with_links(
                            &provenance,
                            vec![positional_ref(
                                "reaching_definition",
                                &f.function,
                                &f.variable,
                                f.use_pos.row,
                                f.use_pos.col,
                            )],
                            false,
                        ),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} uninitialized uses", total);
        }
    } else if analysis == "interprocedural-summaries" {
        // File-scope analysis: join call-site evidence across all
        // function graphs lowered from this file (roadmap 2D/D4).
        // Summaries are context-insensitive and variant-agnostic by
        // design, so facts are tagged with the base `--variant` only.
        // Pass graph references — the pipeline keeps `(graph, variant)`
        // pairs and summaries are variant-agnostic, so no clone is
        // needed (AUDIT-DF-002).
        let graph_refs: Vec<&strata_core::dataflow::FunctionGraph> =
            graphs.iter().map(|(g, _)| g).collect();
        let set = interprocedural_summaries(&graph_refs);
        if json {
            for s in &set.summaries {
                json_functions.push(serde_json::json!({
                    "function": s.function,
                    "entity": s.entity,
                    "params": s.params,
                    "returns": s.returns,
                    "call_sites": s.call_sites,
                    "unresolved_calls": set.unresolved_calls,
                    "ambiguous_calls": set.ambiguous_calls,
                }));
                json_total += 1;
            }
        } else {
            for s in &set.summaries {
                let _ = writeln!(out, "function {}", s.function);
                for p in &s.params {
                    let _ = writeln!(out, "  param {} = {}", p.name, p.cell.label());
                }
                let _ = writeln!(
                    out,
                    "  returns {} ({} call site{})",
                    s.returns.label(),
                    s.call_sites,
                    if s.call_sites == 1 { "" } else { "s" }
                );
            }
            let _ = writeln!(
                out,
                "{} function summaries; {} unresolved call{}, {} ambiguous call{}",
                set.summaries.len(),
                set.unresolved_calls,
                if set.unresolved_calls == 1 { "" } else { "s" },
                set.ambiguous_calls,
                if set.ambiguous_calls == 1 { "" } else { "s" },
            );
        }
        if dest.active() {
            for summary in &set.summaries {
                let fact = Fact::FunctionSummary {
                    analysis: analysis.to_string(),
                    function: summary.function.clone(),
                    summary: summary.clone(),
                    unresolved_calls: set.unresolved_calls,
                    ambiguous_calls: set.ambiguous_calls,
                    provenance: provenance.clone(),
                };
                dest.insert(fact, variant.clone());
            }
        }
    } else if analysis == "effect-analysis" {
        // File-scope analysis like interprocedural-summaries:
        // vocabulary-classified call-site effects plus propagation
        // through resolved same-file callees (roadmap 2D/D6 item 5
        // first slice). The vocabulary is keyed by language tag,
        // derived from the file extension.
        let graph_refs: Vec<&strata_core::dataflow::FunctionGraph> =
            graphs.iter().map(|(g, _)| g).collect();
        let language = match ext {
            Some("rs") => "rust",
            Some("py") => "python",
            Some("go") => "go",
            Some("c") | Some("h") => "c",
            Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
                "cpp"
            }
            Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => "js",
            Some("ts") | Some("tsx") | Some("mts") | Some("cts") => "ts",
            Some("java") => "java",
            _ => unreachable!("extension checked above"),
        };
        let set = effect_analysis(&graph_refs, language);
        if json {
            for s in &set.summaries {
                json_functions.push(serde_json::json!({
                    "function": s.function,
                    "entity": s.entity,
                    "deferred": s.deferred,
                    "effects": s.effects.iter().map(|k| k.label()).collect::<Vec<_>>(),
                    "direct": s.direct.iter().map(|k| k.label()).collect::<Vec<_>>(),
                    "sites": s
                        .sites
                        .iter()
                        .map(|site| serde_json::json!({
                            "callee": site.callee,
                            "kinds": site.kinds.iter().map(|k| k.label()).collect::<Vec<_>>(),
                            "pos": site.pos,
                        }))
                        .collect::<Vec<_>>(),
                    "sites_truncated": s.sites_truncated,
                    "propagated_from": s.propagated_from,
                    "unresolved_calls": set.unresolved_calls,
                    "ambiguous_calls": set.ambiguous_calls,
                }));
                json_total += 1;
            }
        } else {
            for s in &set.summaries {
                let _ = writeln!(out, "function {}", s.function);
                let kinds = s
                    .effects
                    .iter()
                    .map(|k| k.label())
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = writeln!(out, "  effects: {kinds}");
                if !s.direct.is_empty() {
                    let direct = s
                        .direct
                        .iter()
                        .map(|k| k.label())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let _ = writeln!(out, "  direct: {direct}");
                }
                for site in &s.sites {
                    let site_kinds = site
                        .kinds
                        .iter()
                        .map(|k| k.label())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let _ = writeln!(
                        out,
                        "    site '{}' at {}:{} -> {}",
                        site.callee,
                        site.pos.row + 1,
                        site.pos.col,
                        site_kinds
                    );
                }
                if s.sites_truncated {
                    let _ = writeln!(out, "    ... sites truncated");
                }
                if !s.propagated_from.is_empty() {
                    let _ = writeln!(out, "  propagated from: {}", s.propagated_from.join(", "));
                }
            }
            let _ = writeln!(
                out,
                "{} function effect summaries; {} unresolved call{}, {} ambiguous call{}",
                set.summaries.len(),
                set.unresolved_calls,
                if set.unresolved_calls == 1 { "" } else { "s" },
                set.ambiguous_calls,
                if set.ambiguous_calls == 1 { "" } else { "s" },
            );
        }
        if dest.active() {
            for summary in &set.summaries {
                let fact = Fact::FunctionEffects {
                    analysis: analysis.to_string(),
                    function: summary.function.clone(),
                    effects: summary.clone(),
                    unresolved_calls: set.unresolved_calls,
                    ambiguous_calls: set.ambiguous_calls,
                    provenance: provenance.clone(),
                };
                dest.insert(fact, variant.clone());
            }
        }
    } else {
        let mut total = 0usize;
        for (graph, graph_variant) in graphs {
            let stored_variant = if dest.active() {
                variant.merge(graph_variant)
            } else {
                None
            };
            let results = reaching_definitions(graph);
            if results.is_empty() {
                continue;
            }
            if json {
                json_functions.push(serde_json::json!({
                    "function": graph.name,
                    "results": results,
                }));
                json_total += results.len();
            } else {
                let _ = writeln!(out, "function {}", graph.name);
            }
            for r in &results {
                total += 1;
                if !json {
                    let _ = writeln!(
                        out,
                        "  use '{}' at {}:{}",
                        r.variable,
                        r.use_pos.row + 1,
                        r.use_pos.col
                    );
                    if r.reaching.is_empty() {
                        let _ = writeln!(out, "    <- no reaching definition");
                    }
                    for d in &r.reaching {
                        let _ = writeln!(
                            out,
                            "    <- def '{}' at {}:{}",
                            d.variable,
                            d.pos.row + 1,
                            d.pos.col
                        );
                    }
                }
                if dest.active() {
                    let fact = Fact::ReachingDefinition {
                        analysis: analysis.to_string(),
                        function: r.function.clone(),
                        variable: r.variable.clone(),
                        use_row: r.use_pos.row,
                        use_col: r.use_pos.col,
                        reaching: r
                            .reaching
                            .iter()
                            .map(|d| DefSite {
                                variable: d.variable.clone(),
                                row: d.pos.row,
                                col: d.pos.col,
                            })
                            .collect(),
                        provenance: provenance.clone(),
                    };
                    if let Some(fact_variant) = &stored_variant {
                        dest.insert(fact, fact_variant.clone());
                    }
                }
            }
        }
        if !json {
            let _ = writeln!(out, "{} reaching-definition results", total);
        }
    }
    if json {
        let doc = serde_json::json!({
            "file": path.display().to_string(),
            "analysis": analysis,
            "pass": pass_meta,
            "total": json_total,
            "functions": json_functions,
            "diagnostics": parse_diags,
        });
        let env = ResultEnvelope::new(
            "dataflow",
            serde_json::json!({
                "file": path.display().to_string(),
                "analysis": analysis,
                "variant": variant.to_canonical_string(),
            }),
            doc,
        )
        .snapshot(SnapshotInfo::for_path(
            &path.display().to_string(),
            Some(&variant),
        ))
        .limitations(provenance.assumptions.iter().cloned())
        .status(if parse_diags.is_empty() {
            ResultStatus::Ok
        } else {
            ResultStatus::Partial
        });
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    }
    (ExitCode::SUCCESS, true)
}
