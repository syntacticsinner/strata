//! `strata analyze`: run the repository-level analysis suite and store
//! its facts in one pass (roadmap 2G/G5).
//!
//! v1 covers the repository-scoped passes that already have reusable
//! pipelines: semantic entity extraction (`entities`), language/tool
//! version detection (`versions`), dependency-version detection
//! (`deps`), build-manifest diagnostics (`build-model`, 2B/B5), and
//! concept classification (`concepts`). `--with-callgraph`
//! adds project call graphs over corpus-style entry seeds
//! (`calls::build_call_graph` + `store_call_edges`) and
//! `--with-dataflow` runs every `strata dataflow` analysis over every
//! supported source file through `cli::dataflow::run` with output
//! suppressed — both opt-in because they are the expensive passes.

use std::io;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use strata_core::config::ProjectConfig;
use strata_core::deps;
use strata_core::fact_store::{Certainty, Fact, FactStore, Provenance};
use strata_core::profiles::AnalysisProfile;
use strata_core::variant::Variant;
use strata_core::{capabilities, versions};

use crate::{concepts, entities};

/// Counts of what one `analyze` run produced.
#[derive(Debug, Default)]
pub struct AnalyzeSummary {
    /// Files lowered to a semantic model.
    pub files: usize,
    /// `semantic_entity` facts stored.
    pub entities: usize,
    /// `symbol` facts stored.
    pub symbols: usize,
    /// `import` facts stored.
    pub imports: usize,
    /// Call sites recorded on entity facts (not `call_edge` facts).
    pub call_sites: usize,
    /// `concept_classification` facts stored.
    pub classifications: usize,
    /// `language_version` facts stored.
    pub language_versions: usize,
    /// `language_capability` facts stored (KB verdicts per gated
    /// feature per detected declaration).
    pub language_capabilities: usize,
    /// `dependency_version` facts stored.
    pub dependency_versions: usize,
    /// `diagnostic` facts stored from build-manifest lowerings
    /// (`build-model` producer, roadmap 2B/B5).
    pub build_diagnostics: usize,
    /// Canonical `BuildProject` facts stored (`build_project`/
    /// `build_unit`/`build_target`/`build_edge`/`package_dependency`/
    /// `build_command`/`variant_source`, roadmap 2B).
    pub build_projects: usize,
    /// Canonical `build_unit` facts stored.
    pub build_units: usize,
    /// Canonical `build_target` facts stored.
    pub build_targets: usize,
    /// Canonical `build_edge` facts stored.
    pub build_edges: usize,
    /// Canonical `package_dependency` facts stored.
    pub build_packages: usize,
    /// Canonical `build_command` facts stored.
    pub build_commands: usize,
    /// Canonical `variant_source` facts stored.
    pub build_variant_sources: usize,
    /// Call-graph seeds successfully built (`--with-callgraph`).
    pub call_graphs: usize,
    /// Call edges across built call graphs (`--with-callgraph`; edges
    /// conflicting with the invocation variant are skipped at store
    /// time, so this may over-count stored `call_edge` facts).
    pub call_edges: usize,
    /// `dataflow::<analysis>` runs that completed (`--with-dataflow`).
    pub dataflow_runs: usize,
    /// `dataflow::<analysis>` runs that failed (`--with-dataflow`).
    pub dataflow_failures: usize,
    /// `dataflow::<analysis>` runs skipped because the file's input
    /// digest matched the stored one (`--with-dataflow`, roadmap 4.1
    /// B8) — existing facts were kept untouched. Counted in the same
    /// file×analysis units as `dataflow_runs`.
    pub dataflow_skipped: usize,
    /// Files skipped by the `entities` pass because their stored
    /// input digest matched (roadmap 4.1 digest-skip extension) —
    /// their facts were kept untouched.
    pub entities_skipped: usize,
    /// `1` when the `concepts` pass was skipped because the stored
    /// whole-pass input digest matched (roadmap 4.1 digest-skip
    /// extension) — classifications were kept untouched.
    pub concepts_skipped: usize,
    /// Call-graph seeds skipped by the `callgraph` pass because the
    /// stored whole-pass input digest matched (roadmap 4.1 digest-skip
    /// extension) — their `call_edge` facts were kept untouched.
    pub callgraph_skipped: usize,
    /// Analysis profile selected via `--profile` (2D/D5), when given.
    pub analysis_profile: Option<&'static str>,
    /// Per-pass elapsed milliseconds (`entities`, `versions`, `deps`,
    /// `build-model`, `scan`, `dataflow`, `concepts`, `callgraph`),
    /// mirroring `corpus run`'s `stages_ms` so perf regressions are
    /// measurable from `--json` output (roadmap 4.1).
    pub stages_ms: std::collections::BTreeMap<String, u64>,
}

/// Options for [`run`], grouped to keep the signature readable.
#[derive(Debug, Default)]
pub struct AnalyzeOptions<'a> {
    /// Variant tagging every stored fact.
    pub variant: Option<&'a Variant>,
    /// File-defined concept paths on top of builtins + config.
    pub extra_definitions: &'a [PathBuf],
    /// Discovered project config, when present.
    pub config: Option<&'a ProjectConfig>,
    /// Run project call graphs over entry seeds and store `call_edge`
    /// facts (same pipeline as `strata calls --db`).
    pub with_callgraph: bool,
    /// Run every data-flow analysis over every supported source file
    /// and store facts (same pipeline as `strata dataflow --db`).
    pub with_dataflow: bool,
    /// Fact-store path handed to the per-file dataflow runs so they
    /// store into the same database `analyze` writes to. Also excluded
    /// from the concepts pass digest's file set (a pass output, not an
    /// input — roadmap 4.1 digest-skip extension).
    pub dataflow_db: Option<&'a str>,
    /// Optional content-addressed artifact cache dir (`--cache`):
    /// semantic models, entity variants, CFGs, and project call
    /// graphs are reused across runs (roadmap 4.1).
    pub cache_dir: Option<&'a str>,
    /// Analysis profile (`--profile`, roadmap 2D/D5) selecting the
    /// `--with-dataflow` analysis set and recorded in fact provenance.
    /// `None` runs every shipped analysis (the `cli`/`corpus`/`deep`
    /// profile sets today).
    pub profile: Option<AnalysisProfile>,
}

/// Limitations surfaced in the result envelope for the passes `analyze`
/// did not run.
pub fn limitations(with_dataflow: bool, with_callgraph: bool) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !with_dataflow {
        out.push(
            "per-function dataflow analyses are not included; pass --with-dataflow or run `strata dataflow` per file",
        );
    }
    if !with_callgraph {
        out.push(
            "call graphs are not included; pass --with-callgraph or run `strata calls` per crate root/script",
        );
    }
    out
}

/// Data-flow analyses `--with-dataflow` runs per file — the full set
/// `strata dataflow --analysis` accepts (`core::dataflow::ANALYSES`,
/// mirrored by the `dataflow.*` entries in `core::passes::PASSES`),
/// narrowed to the profile's selection when `--profile` is given
/// (2D/D5; only `editor` narrows today).
fn dataflow_analyses(profile: Option<AnalysisProfile>) -> &'static [&'static str] {
    profile.map_or(strata_core::dataflow::ANALYSES, |p| p.dataflow_analyses())
}

/// File extensions `strata dataflow` supports.
const DATAFLOW_EXTENSIONS: &[&str] = &[
    "rs", "py", "go", "c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx", "js", "jsx", "mjs", "cjs",
    "ts", "tsx", "mts", "cts", "java",
];

/// `true` when `engine` is enabled by the project config (or no
/// config applies). Prints the same one-line notice `engine_disabled`
/// uses so `analyze` respects `[analysis] enabled` like the
/// individual commands do.
fn engine_disabled(config: Option<&ProjectConfig>, engine: &str) -> bool {
    match config {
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

/// Run the repository-level analysis suite against `root`, storing all
/// produced facts in `store`. `opts` carries the variant, concept
/// definition paths, project config, and the opt-in expensive passes.
///
/// Fact replacement mirrors the individual commands: entity/diagnostic
/// facts are replaced per file, classifications per repository scope,
/// version/dependency facts per variant, call edges per seed, and
/// dataflow facts per file per analysis.
///
/// Each pass honors the `[analysis] enabled` engine whitelist from
/// `opts.config`, matching the gating of the standalone commands
/// (`entities`, `versions`, `deps`, `concepts`, `callgraph`,
/// `dataflow.<name>`).
pub fn run(root: &Path, store: &FactStore, opts: &AnalyzeOptions) -> io::Result<AnalyzeSummary> {
    let mut summary = AnalyzeSummary::default();
    let variant = opts.variant.cloned().unwrap_or_default();
    let config = opts.config;
    // One cache shared by every phase: semantic models (`entities` +
    // `concepts`), entity variants, CFGs (`dataflow`), and project
    // call graphs (`callgraph` + concepts call evidence).
    let cache = opts
        .cache_dir
        .and_then(|d| strata_core::cache::ContentCache::open(d).ok());

    // Semantic entities: files, symbols, imports, parse diagnostics.
    let t = std::time::Instant::now();
    if !engine_disabled(config, "entities") {
        let es = entities::extract_entities(root, Some(store), &variant, config, cache.as_ref())?;
        summary.files = es.files;
        summary.entities = es.entities;
        summary.symbols = es.symbols;
        summary.imports = es.imports;
        summary.call_sites = es.calls;
        summary.entities_skipped = es.skipped;
    }
    summary
        .stages_ms
        .insert("entities".into(), t.elapsed().as_millis() as u64);

    // Language/tool version declarations.
    let t = std::time::Instant::now();
    if !engine_disabled(config, "versions") {
        let found_versions = versions::detect_versions(root)?;
        summary.language_versions = found_versions.len();
        summary.language_capabilities =
            store_versions(store, root, &found_versions, &variant, config)?;
    }
    summary
        .stages_ms
        .insert("versions".into(), t.elapsed().as_millis() as u64);

    // Dependency versions from lockfiles/requirements files.
    let t = std::time::Instant::now();
    if !engine_disabled(config, "deps") {
        let found_deps = deps::detect_dependencies(root)?;
        store_dependencies(store, root, &found_deps, &variant, config)?;
        summary.dependency_versions = found_deps.len();
    }
    summary
        .stages_ms
        .insert("deps".into(), t.elapsed().as_millis() as u64);

    // Build-manifest facts (2B/B5 + fact-family persistence): every
    // recognized manifest under the repo is parsed and lowered into
    // the canonical `BuildProject`; unsupported/over-approximated
    // constructs surface as `diagnostic` facts and the canonical
    // project/target/edge/package fragments persist as `build_project`/
    // `build_target`/`build_edge`/`package_dependency` facts — all
    // under the `build-model` producer with one scoped replace.
    let t = std::time::Instant::now();
    if !engine_disabled(config, "build-model") {
        let scan_opts = config.map(|c| c.scan_options()).unwrap_or_default();
        let repo = strata_core::scan::scan_repository_opts(root, &scan_opts)?;
        let entries = crate::buildmodel::discover_entries(&repo.files);
        let counts = crate::buildmodel::store_projects(store, root, &entries, &variant, config)?;
        summary.build_diagnostics = counts.diagnostics;
        summary.build_projects = counts.projects;
        summary.build_units = counts.units;
        summary.build_targets = counts.targets;
        summary.build_edges = counts.edges;
        summary.build_packages = counts.packages;
        summary.build_commands = counts.commands;
        summary.build_variant_sources = counts.variant_sources;
    }
    summary
        .stages_ms
        .insert("build-model".into(), t.elapsed().as_millis() as u64);

    // Opt-in expensive passes share one plain scan (neither honors
    // config excludes — the same file set `scan_repository` produced
    // for each phase independently, roadmap 4.1). Error semantics
    // match the old per-phase scans: `run_callgraph` propagated scan
    // failures while `run_dataflow` skipped silently.
    let callgraph_enabled = opts.with_callgraph && !engine_disabled(config, "callgraph");
    let needs_plain_scan = opts.with_dataflow || callgraph_enabled;
    let t = std::time::Instant::now();
    let plain_repo = if needs_plain_scan {
        match strata_core::scan::scan_repository(root) {
            Ok(r) => Some(r),
            Err(e) => {
                if callgraph_enabled {
                    return Err(e);
                }
                None
            }
        }
    } else {
        None
    };
    summary
        .stages_ms
        .insert("scan".into(), t.elapsed().as_millis() as u64);

    // Opt-in data-flow pass runs before concept classification so
    // `--with-dataflow` findings are visible to `dataflow_evidence`
    // predicates in the same invocation (2F/F2); without the flag,
    // classification still sees data-flow facts already in the store.
    let t = std::time::Instant::now();
    if opts.with_dataflow {
        run_dataflow(root, store, opts, plain_repo.as_ref(), &mut summary);
    }
    summary
        .stages_ms
        .insert("dataflow".into(), t.elapsed().as_millis() as u64);

    // Concept classification (builtin + config + --definitions).
    let t = std::time::Instant::now();
    if !engine_disabled(config, "concepts") {
        let mut definition_paths = opts.extra_definitions.to_vec();
        let disabled: &[String] = config.map(|c| c.concept_disable.as_slice()).unwrap_or(&[]);
        if let Some(c) = config {
            definition_paths.extend(c.concept_definition_paths());
        }
        let definitions = concepts::load_definitions_filtered(&definition_paths, disabled)?;
        let evidence =
            concepts::load_dataflow_evidence(store, root, &variant).map_err(io::Error::other)?;
        // Whole-pass digest skip (roadmap 4.1): hash every input the
        // classification can observe — scanned file contents, config
        // + definition + evidence inputs — and skip
        // `load_context`/profiles/classification/fact rewrites when
        // the stored digest matches. `store_classifications`
        // invalidates the row on every store-backed write, so a
        // matching digest always means "analyze last stored these
        // facts under these inputs".
        // Pass outputs (the fact store, the artifact cache dir) are
        // excluded from the digest's file set — they churn every run
        // without being classification inputs.
        let mut excluded_paths: Vec<PathBuf> = Vec::new();
        if let Some(p) = opts.dataflow_db {
            excluded_paths.push(PathBuf::from(p));
        }
        if let Some(d) = opts.cache_dir {
            excluded_paths.push(PathBuf::from(d));
        }
        let pass_digest = concepts::pass_input_digest(
            root,
            &variant,
            &definition_paths,
            config,
            &evidence,
            &excluded_paths,
        );
        let digest_key = {
            let s = root.display().to_string();
            s.trim_end_matches('/').to_string()
        };
        let stored_digests = match store.input_digests(concepts::DIGEST_SCOPE) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("warning: cannot read input digests ({e}); recomputing concepts");
                None
            }
        };
        let skip = match (&pass_digest, &stored_digests) {
            (Some(dg), Some(m)) => m.get(&digest_key).is_some_and(|s| s == dg),
            _ => false,
        };
        if skip {
            summary.concepts_skipped += 1;
        } else {
            let (classifications, entity_variants) = concepts::classify_repository_with_cache(
                root,
                &definitions,
                &evidence,
                cache.as_ref(),
            )?;
            concepts::store_classifications(
                store,
                &classifications,
                &variant,
                &entity_variants,
                config,
                root,
            )
            .map_err(io::Error::other)?;
            summary.classifications = classifications.len();
            if let Some(dg) = &pass_digest {
                let _ = store.put_input_digest(concepts::DIGEST_SCOPE, &digest_key, dg);
            }
        }
    }
    summary
        .stages_ms
        .insert("concepts".into(), t.elapsed().as_millis() as u64);

    // Opt-in expensive passes.
    let t = std::time::Instant::now();
    if opts.with_callgraph && !engine_disabled(config, "callgraph") {
        let mut excluded_paths: Vec<PathBuf> = Vec::new();
        if let Some(p) = opts.dataflow_db {
            excluded_paths.push(PathBuf::from(p));
        }
        if let Some(d) = opts.cache_dir {
            excluded_paths.push(PathBuf::from(d));
        }
        run_callgraph(
            root,
            store,
            &variant,
            config,
            cache.as_ref(),
            plain_repo.as_ref(),
            &excluded_paths,
            &mut summary,
        )?;
    }
    summary
        .stages_ms
        .insert("callgraph".into(), t.elapsed().as_millis() as u64);
    summary.analysis_profile = opts.profile.map(|p| p.name());

    Ok(summary)
}

/// Build project call graphs over corpus-style entry seeds and store
/// their edges — the same `calls::build_call_graph` +
/// `store_call_edges` pipeline `strata calls --db` uses, applied to a
/// bounded seed set rather than one user-chosen entry point.
#[allow(clippy::too_many_arguments)]
fn run_callgraph(
    root: &Path,
    store: &FactStore,
    variant: &Variant,
    config: Option<&ProjectConfig>,
    cache: Option<&strata_core::cache::ContentCache>,
    repo: Option<&strata_core::scan::Repository>,
    excluded_paths: &[PathBuf],
    summary: &mut AnalyzeSummary,
) -> io::Result<()> {
    // Entity ids are relativized against the (canonicalized) analyze
    // root so `call_edge` endpoints match the repo-relative ids
    // `entities`/`concepts` store for the same run. `repo` is the
    // shared plain scan `run` already performed; `None` is unreachable
    // here (a scan failure returned early), but treat it as empty.
    let Some(repo) = repo else {
        return Ok(());
    };
    let rel_base = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let seeds = crate::corpus::callgraph_seeds(&repo.files);
    // Whole-pass digest skip (roadmap 4.1): hash every input the
    // graphs + fact writes can observe — scanned file contents,
    // per-seed loader scopes (including files the scan does not
    // cover), compile-command databases, config + variant provenance
    // — and skip `tree_key` walks, cache reads, project loads, and
    // fact rewrites when the stored digest matches.
    // `store_call_edges` invalidates the row on every store-backed
    // rewrite, so a matching digest always means "analyze last stored
    // these facts under these inputs". The digest key is the
    // canonical root (`rel_base`), the same value
    // `store_call_edges_inner` deletes on rewrite.
    let digest_key = rel_base.display().to_string();
    let pass_digest = crate::calls::analyze_pass_input_digest(
        root,
        &rel_base,
        repo,
        variant,
        config,
        excluded_paths,
    );
    let stored_digests = match store.input_digests(crate::calls::ANALYZE_DIGEST_SCOPE) {
        Ok(m) => Some(m),
        Err(e) => {
            eprintln!("warning: cannot read input digests ({e}); recomputing call graphs");
            None
        }
    };
    let skip = match (&pass_digest, &stored_digests) {
        (Some(dg), Some(m)) => m.get(&digest_key).is_some_and(|s| s == dg),
        _ => false,
    };
    if skip {
        summary.callgraph_skipped = seeds.len();
        return Ok(());
    }
    // Build graphs in parallel (ordered collect), then store serially
    // in seed order — project loaders/JSON decodes are the expensive
    // part and are independent per seed; fact writes stay ordered
    // (roadmap 4.1 rayon contract).
    let built: Vec<(
        PathBuf,
        Result<strata_frontends::callgraph::CallGraph, std::io::Error>,
    )> = seeds
        .par_iter()
        .map(|seed| {
            let graph = match cache {
                Some(c) => crate::calls::cached_call_graph(c, seed),
                None => crate::calls::build_call_graph(seed),
            };
            (seed.clone(), graph)
        })
        .collect();
    for (seed, graph) in built {
        let Ok(graph) = graph else {
            // A seed whose loader fails (e.g. no buildable package)
            // is skipped, not fatal — mirrors corpus metrics.
            continue;
        };
        let (producer, assumptions) = crate::calls::call_graph_producer(&seed);
        let edge_count = graph.edges.len();
        // store_call_edges performs its own replace-on-rerun delete
        // scoped to producer + seed.
        crate::calls::store_call_edges(
            store,
            &seed,
            &rel_base,
            &graph,
            producer,
            assumptions,
            variant,
            config,
        )
        .map_err(io::Error::other)?;
        summary.call_graphs += 1;
        summary.call_edges += edge_count;
    }
    if let Some(dg) = &pass_digest {
        let _ = store.put_input_digest(crate::calls::ANALYZE_DIGEST_SCOPE, &digest_key, dg);
    }
    Ok(())
}

/// Run every data-flow analysis over every supported source file via
/// `cli::dataflow::run_many` with output sent to a sink — one parse +
/// CFG lowering + store connection per file shared across the whole
/// analysis set (roadmap 4.1 lossless batching; previously each
/// (file, analysis) pair re-parsed and re-opened the store).
/// Failures are counted, not fatal — one bad file must not abort
/// the suite.
fn run_dataflow(
    root: &Path,
    store: &FactStore,
    opts: &AnalyzeOptions,
    repo: Option<&strata_core::scan::Repository>,
    summary: &mut AnalyzeSummary,
) {
    // `repo` is the shared plain scan `run` already performed; `None`
    // means the scan failed (or was skipped) — the old per-phase scan
    // returned early on failure, so do the same.
    let Some(repo) = repo else {
        return;
    };
    // Honor per-analysis `dataflow.<name>` engine gates, matching
    // `strata dataflow --analysis <name>`; the profile narrows the
    // candidate set first (2D/D5).
    let profile_name = opts.profile.map(|p| p.name().to_string());
    let analyses: Vec<String> = dataflow_analyses(opts.profile)
        .iter()
        .copied()
        .filter(|a| {
            opts.config
                .map(|c| c.engine_enabled(&format!("dataflow.{a}")))
                .unwrap_or(true)
        })
        .map(str::to_string)
        .collect();
    if analyses.is_empty() {
        return;
    }
    let db_path = opts.dataflow_db.map(str::to_string);
    // `function_id` entity ids relativize against the canonicalized
    // analyze root — the same base `run_callgraph` uses — so
    // `function_summary` entities match `entities`/`call_edge` ids.
    let rel_base = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let variant = opts.variant.cloned().unwrap_or_default();
    // Compute/store split (roadmap 4.1 B7): parse + CFG lowering +
    // all analysis compute runs in parallel across files (ordered
    // collect per chunk); fact writes stay serial in file order so
    // rowids and replace-on-rerun semantics are unchanged — the
    // same contract `entities::extract_entities` follows.
    // Chunks bound peak memory of collected `(fact, variant)` pairs.
    const COMPUTE_CHUNK: usize = 128;
    let files: Vec<_> = repo
        .files
        .iter()
        .filter(|file| {
            file.absolute_path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| DATAFLOW_EXTENSIONS.contains(&e))
        })
        .collect();
    // Digest-skip incremental reruns (roadmap 4.1 B8): hash every
    // file's dataflow inputs in parallel (content bytes, extension,
    // compile-command defines, config provenance) and skip files
    // whose stored digest matches — their facts are already correct,
    // so no parse, analysis, delete, or insert runs for them. The
    // digest covers every input the compute can observe; anything
    // not covered would be a correctness bug, not a perf issue.
    let digest_ctx = crate::dataflow::DigestContext::new(
        &analyses,
        &variant,
        profile_name.as_deref(),
        &rel_base,
        opts.cache_dir,
    );
    let config_memo = std::sync::Mutex::new(std::collections::HashMap::new());
    let digests: Vec<crate::dataflow::FileDigest> = files
        .par_iter()
        .map(|file| crate::dataflow::file_digest(&file.absolute_path, &digest_ctx, &config_memo))
        .collect();
    let stored = match store.input_digests(crate::dataflow::ANALYZE_DIGEST_SCOPE) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("warning: cannot read input digests ({e}); recomputing all files");
            std::collections::HashMap::new()
        }
    };
    let mut skipped = 0usize;
    let mut todo: Vec<&crate::dataflow::FileDigest> = Vec::with_capacity(digests.len());
    for d in &digests {
        // `digest: None` (unreadable file) is a forced miss so the
        // compute path reports the error exactly as before.
        if d.digest
            .as_ref()
            .is_some_and(|dg| stored.get(&d.source) == Some(dg))
        {
            skipped += analyses.len();
        } else {
            todo.push(d);
        }
    }
    summary.dataflow_skipped += skipped;
    for chunk in todo.chunks(COMPUTE_CHUNK) {
        let comps: Vec<Result<crate::dataflow::FileComputation, std::process::ExitCode>> = chunk
            .par_iter()
            .map(|d| {
                crate::dataflow::compute_file(
                    &d.source,
                    &analyses,
                    crate::dataflow::DataflowOptions {
                        db_path: db_path.clone(),
                        cache_dir: opts.cache_dir.map(str::to_string),
                        analysis: String::new(),
                        variant: variant.clone(),
                        profile: profile_name.clone(),
                        entity_base: Some(rel_base.clone()),
                        json: false,
                    },
                    true,
                    None,
                )
            })
            .collect();
        for (d, comp) in chunk.iter().zip(comps) {
            match comp {
                Ok(comp) => {
                    let mut sink = std::io::sink();
                    match store.transact(|s| {
                        crate::dataflow::emit_file_computation(Some(s), &comp, &mut sink)
                    }) {
                        // Per-analysis exit codes.
                        Ok(Ok(codes)) => {
                            for code in &codes {
                                if *code == std::process::ExitCode::SUCCESS {
                                    summary.dataflow_runs += 1;
                                } else {
                                    summary.dataflow_failures += 1;
                                }
                            }
                            // Record the input digest only when every
                            // analysis succeeded — a partial failure
                            // must retry the file next run rather than
                            // skip it forever.
                            if codes.iter().all(|c| *c == std::process::ExitCode::SUCCESS) {
                                if let Some(dg) = &d.digest {
                                    let _ = store.put_input_digest(
                                        crate::dataflow::ANALYZE_DIGEST_SCOPE,
                                        &d.source,
                                        dg,
                                    );
                                }
                            }
                        }
                        // File-level store failure or emit-side
                        // preparation failure (already reported):
                        // every analysis for this file fails,
                        // matching the per-analysis `run` behavior.
                        Ok(Err(_)) | Err(_) => {
                            summary.dataflow_failures += analyses.len();
                        }
                    }
                }
                // Preparation failed (unreadable file): every
                // analysis for this file fails.
                Err(_) => summary.dataflow_failures += analyses.len(),
            }
        }
    }
}

/// Store `language_version` facts, replacing prior facts for this
/// producer/scope/variant (same policy as `strata versions --db`).
fn store_versions(
    store: &FactStore,
    root: &Path,
    found: &[versions::LanguageVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<usize> {
    // One transaction for the version + capability facts collapses
    // the per-fact autocommits into a single commit (roadmap 4.1).
    store
        .transact(|_| store_versions_inner(store, root, found, variant, config))
        .map_err(io::Error::other)?
}

fn store_versions_inner(
    store: &FactStore,
    root: &Path,
    found: &[versions::LanguageVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<usize> {
    let scope = root.display().to_string();
    store
        .delete_for_source_and_variant("version-detection", &scope, variant)
        .map_err(io::Error::other)?;
    let mut capabilities_stored = 0usize;
    for v in found {
        let mut assumptions = vec![format!("declared in repository {scope}")];
        if let Some(c) = config {
            assumptions.push(c.provenance_assumption());
        }
        let fact = Fact::LanguageVersion {
            name: v.name.clone(),
            version: v.version.clone(),
            kind: v.kind.name().to_string(),
            source_file: v.source.display().to_string(),
            provenance: Provenance {
                source: v.source.display().to_string(),
                producer: "version-detection".to_string(),
                configuration: None,
                assumptions,
                certainty: Certainty::Certain,
                ..Default::default()
            },
        };
        store
            .insert_with_variant(&fact, variant)
            .map_err(io::Error::other)?;
    }
    // Capability verdicts for every KB feature under each detected
    // declaration (audit F3) — same producer/scope/variant so the
    // scoped delete above covers both families on rerun.
    for v in found {
        for f in capabilities::for_language(&v.name) {
            let fact = Fact::LanguageCapability {
                language: v.name.clone(),
                feature: f.feature.to_string(),
                since: f.since.to_string(),
                availability: capabilities::evaluate(f, v).as_str().to_string(),
                source_file: v.source.display().to_string(),
                provenance: Provenance {
                    source: v.source.display().to_string(),
                    producer: "version-detection".to_string(),
                    configuration: None,
                    assumptions: vec![format!("declared in repository {scope}")],
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            };
            store
                .insert_with_variant(&fact, variant)
                .map_err(io::Error::other)?;
            capabilities_stored += 1;
        }
    }
    Ok(capabilities_stored)
}

/// Store `dependency_version` facts, replacing prior facts for this
/// producer/scope/variant (same policy as `strata deps --db`).
fn store_dependencies(
    store: &FactStore,
    root: &Path,
    found: &[deps::DependencyVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<()> {
    // One transaction for the dependency facts collapses the
    // per-fact autocommits into a single commit (roadmap 4.1).
    store
        .transact(|_| store_dependencies_inner(store, root, found, variant, config))
        .map_err(io::Error::other)?
}

fn store_dependencies_inner(
    store: &FactStore,
    root: &Path,
    found: &[deps::DependencyVersion],
    variant: &Variant,
    config: Option<&ProjectConfig>,
) -> io::Result<()> {
    let scope = root.display().to_string();
    store
        .delete_for_source_and_variant("dependency-detection", &scope, variant)
        .map_err(io::Error::other)?;
    for d in found {
        let mut assumptions = vec![format!("detected in repository {scope}")];
        if let Some(c) = config {
            assumptions.push(c.provenance_assumption());
        }
        let fact = Fact::DependencyVersion {
            name: d.name.clone(),
            version: d.version.clone(),
            ecosystem: d.ecosystem.to_string(),
            source_file: d.source.display().to_string(),
            provenance: Provenance {
                source: d.source.display().to_string(),
                producer: "dependency-detection".to_string(),
                configuration: None,
                assumptions,
                certainty: Certainty::Certain,
                ..Default::default()
            },
        };
        store
            .insert_with_variant(&fact, variant)
            .map_err(io::Error::other)?;
    }
    Ok(())
}
