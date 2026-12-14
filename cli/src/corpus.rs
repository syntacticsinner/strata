//! `strata corpus`: inspect, validate, and run corpus manifests
//! (roadmap 2H/H1–H4).
//!
//! `strata corpus <manifest>` parses the file, runs structural
//! validation, and reports per-entry status. `strata corpus run
//! <manifest>` checks out each enabled entry (local `path` entries
//! directly; `repo` entries via `git clone`/`checkout` at the pinned
//! `revision` under a checkout directory), scans the entry root, and
//! collects baseline metrics — scan coverage, semantic extraction,
//! parse diagnostics, optional call-graph and data-flow coverage,
//! stage timings, and peak memory. `--baselines <dir>` persists one
//! JSON baseline per project for regression comparison.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use rayon::prelude::*;
use serde::Serialize;
use strata_core::cache::ContentCache;
use strata_core::corpus::{BaselineDelta, CorpusBaseline, CorpusEntry, CorpusManifest};
use strata_core::dataflow::{self, FunctionGraph};
use strata_core::scan::{self, Language, ScanOptions};

use crate::concepts::semantic_file_and_diagnostics_cached_hit;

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

// ---------------------------------------------------------------------------
// `strata corpus run` — checkout, scan, and baseline metrics (2H/H2–H4)
// ---------------------------------------------------------------------------

/// Options for [`run`].
#[derive(Debug, Default)]
pub struct RunOptions {
    /// Directory holding `repo` checkouts. `None` derives
    /// `<repo-root>/target/corpus-checkouts` (or the manifest's own
    /// directory when no repo root is found).
    pub checkout_dir: Option<PathBuf>,
    /// Restrict the run to these project names (empty = all enabled).
    pub only: Vec<String>,
    /// Measure call-graph resolution per entry (seeds project loaders
    /// from a bounded set of entry-point files per language).
    pub with_callgraph: bool,
    /// Lower every scanned source file to CFGs and run all data-flow
    /// analyses, recording per-analysis fact counts. Significantly
    /// slower; intended for baseline runs.
    pub with_dataflow: bool,
    /// Classify repository entities against the builtin concept
    /// catalog and record the verdict distribution (2H/H3 concept
    /// classification metric). Slower still; opt-in.
    pub with_concepts: bool,
    /// Directory receiving per-project baseline JSON files. Each
    /// entry's baseline is written as soon as that entry finishes, so
    /// an interrupted run keeps completed baselines.
    pub baselines_dir: Option<PathBuf>,
    /// Directory receiving one `<project>.json` result file per entry,
    /// written as each entry finishes (crash-safe progress; the final
    /// report still aggregates all entries).
    pub results_dir: Option<PathBuf>,
    /// Abort the run when the process peak RSS (VmHWM) exceeds this
    /// many MiB: remaining entries are reported `skipped` instead of
    /// risking an out-of-memory kill. `None`/`0` disables the guard.
    pub max_rss_mb: Option<u64>,
    /// Reuse prior `ok` results from `results_dir` instead of
    /// re-running those entries (`--resume`). Requires
    /// `results_dir`; a stored result is reused only when its
    /// manifest revision and run-options fingerprint match, so
    /// `error`/`skipped` entries and changed pins/options rerun.
    /// `path` entries carry no revision pin — their freshness is
    /// manifest+options only (delete the results dir to force a
    /// rerun after local edits). `repo` entries without a `revision`
    /// pin float on the remote default branch: `revision` stays
    /// `None` across upstream moves, so `--resume` cannot detect
    /// drift for them either — pin a revision for reproducible
    /// resumes, or delete the results dir to force a rerun.
    pub resume: bool,
}

/// Serializable report for one corpus entry.
#[derive(Debug, Serialize, serde::Deserialize)]
pub struct EntryRun {
    pub project: String,
    /// Revision requested by the manifest.
    pub revision: Option<String>,
    /// `HEAD` commit actually checked out, when known.
    pub resolved_revision: Option<String>,
    pub source: String,
    /// `local` for `path` entries, `git` for cloned `repo` entries.
    pub checkout: String,
    /// `ok`, `skipped`, or `error`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<EntryMetrics>,
    /// Prior baseline metrics loaded from `--baselines`, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_baseline: Option<CorpusBaseline>,
    /// Current-vs-prior metric deltas (roadmap 2H/H4), computed when
    /// both a prior baseline file and current metrics exist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_delta: Option<BaselineDelta>,
    /// FNV-1a fingerprint of the run options that produced this
    /// result (`with_callgraph`/`with_dataflow`/`with_concepts`) —
    /// `--resume` reuses a stored `ok` result only when it matches
    /// the current run's fingerprint. Empty on result files written
    /// before the field existed (never reused).
    #[serde(default)]
    pub options_fingerprint: String,
}

/// Metrics collected for one corpus entry.
#[derive(Debug, Default, Clone, Serialize, serde::Deserialize)]
pub struct EntryMetrics {
    /// Scan root relative to the checkout (the `subdir`, or `.`).
    pub root: String,
    pub files_total: u64,
    pub files_by_language: BTreeMap<String, u64>,
    pub generated_files: u64,
    /// Files lowered to a semantic model (parseable languages only).
    pub files_parsed: u64,
    /// Structured parse/lowering diagnostics across parsed files.
    pub parse_errors: u64,
    pub files_with_parse_errors: u64,
    pub scan_warnings: u64,
    pub symbols: u64,
    pub imports: u64,
    pub call_sites: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callgraph: Option<CallgraphMetrics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataflow: Option<DataflowMetrics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concepts: Option<ConceptMetrics>,
    /// Semantic-artifact cache hits during extraction (2H/H3 cache
    /// hit-rate metric; `0` when no cache was used).
    #[serde(default)]
    pub cache_hits: u64,
    /// Semantic-artifact cache misses during extraction.
    #[serde(default)]
    pub cache_misses: u64,
    /// Per-artifact-kind cache hit/miss counters (`semantic`,
    /// `graphs`, `calls`, `calls-concepts`, `variants`, …) recorded by
    /// the shared [`ContentCache`] during this entry's stages
    /// (roadmap 4.1). Empty when no cache was used.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cache_kinds: BTreeMap<String, strata_core::cache::CacheKindStats>,
    /// Stage name -> elapsed milliseconds.
    pub stages_ms: BTreeMap<String, u64>,
    pub runtime_ms: u64,
    /// Peak resident set size (Linux `/proc`), when measurable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_bytes: Option<u64>,
}

/// Call-graph coverage metrics (with `--with-callgraph`).
#[derive(Debug, Default, Clone, Serialize, serde::Deserialize)]
pub struct CallgraphMetrics {
    /// Project-loader seeds attempted.
    pub seeds: u64,
    /// Seeds that produced a call graph.
    pub seeds_ok: u64,
    /// Union of known function entity ids across seeds.
    pub functions: u64,
    pub edges: u64,
    pub resolved_edges: u64,
    pub unresolved_edges: u64,
    /// First project-loader error encountered, when any seed failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_seed_error: Option<String>,
}

/// Data-flow coverage metrics (with `--with-dataflow`).
#[derive(Debug, Default, Clone, Serialize, serde::Deserialize)]
pub struct DataflowMetrics {
    /// CFG graphs lowered across all parsed files.
    pub graphs: u64,
    /// Facts produced per analysis name.
    pub facts_by_analysis: BTreeMap<String, u64>,
    /// Total facts across all analyses.
    pub facts_total: u64,
}

/// Concept-classification metrics (with `--with-concepts`).
#[derive(Debug, Default, Clone, Serialize, serde::Deserialize)]
pub struct ConceptMetrics {
    /// Entity profiles built for classification.
    pub profiles: u64,
    /// Classifications produced (profiles x applicable concepts).
    pub classifications: u64,
    /// Verdict counts keyed by `match`/`candidate`/`rejected`.
    pub verdicts: BTreeMap<String, u64>,
}

/// Full `corpus run` report.
#[derive(Debug, Serialize)]
pub struct CorpusRunReport {
    pub manifest: String,
    pub checkout_dir: String,
    pub entries: Vec<EntryRun>,
}

/// Run every enabled (or `--only`-selected) manifest entry and collect
/// metrics. Individual entry failures are reported in-band; the run
/// only errors out when the manifest itself cannot be loaded.
pub fn run(manifest_path: &Path, opts: &RunOptions) -> Result<CorpusRunReport, String> {
    run_inner(manifest_path, opts, None)
}

/// Like [`run`], but invokes `on_entry` after each entry completes
/// (including `skipped` entries), so callers can stream progress.
pub fn run_with_progress(
    manifest_path: &Path,
    opts: &RunOptions,
    on_entry: &mut dyn FnMut(&EntryRun),
) -> Result<CorpusRunReport, String> {
    run_inner(manifest_path, opts, Some(on_entry))
}

/// FNV-1a fingerprint of the run options that affect entry metrics —
/// recorded on every `EntryRun` so `--resume` can tell whether a
/// stored result was produced under the same analysis flags.
/// `CACHE_FORMAT_VERSION` is folded in so results written by a
/// different analysis/format generation (e.g. a strata upgrade that
/// adds an analysis or changes semantics) are never reused.
fn options_fingerprint(opts: &RunOptions) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for part in [
        strata_core::cache::CACHE_FORMAT_VERSION.to_string(),
        opts.with_callgraph.to_string(),
        opts.with_dataflow.to_string(),
        opts.with_concepts.to_string(),
    ] {
        for b in part.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Load a prior per-entry result for `--resume`: reusable only when
/// it completed `ok`, its manifest revision still matches, and it was
/// produced under the same run options.
fn prior_result(dir: &Path, entry: &CorpusEntry, fingerprint: &str) -> Option<EntryRun> {
    let path = dir.join(format!("{}.json", slug_for(&entry.project)));
    let run: EntryRun = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    if run.status == "ok"
        && run.project == entry.project
        && run.revision == entry.revision
        && run.options_fingerprint == fingerprint
    {
        Some(run)
    } else {
        None
    }
}

fn run_inner(
    manifest_path: &Path,
    opts: &RunOptions,
    mut on_entry: Option<&mut dyn FnMut(&EntryRun)>,
) -> Result<CorpusRunReport, String> {
    let (manifest, problems) = load_manifest(manifest_path)?;
    for p in &problems {
        eprintln!("problem: {p}");
    }
    let manifest_dir = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let checkout_dir = opts.checkout_dir.clone().unwrap_or_else(|| {
        // Prefer the enclosing repo's gitignored target dir; fall back
        // to a sibling of the manifest.
        let mut dir = manifest_dir.clone();
        for _ in 0..2 {
            if dir.join(".git").exists() {
                return dir.join("target").join("corpus-checkouts");
            }
            if !dir.pop() {
                break;
            }
        }
        manifest_dir.join("corpus-checkouts")
    });
    std::fs::create_dir_all(&checkout_dir)
        .map_err(|e| format!("cannot create checkout dir {}: {e}", checkout_dir.display()))?;

    // Semantic-artifact cache shared across entries: content-keyed, so
    // reuse across projects is safe and repeat runs get cache hits.
    // It lives OUTSIDE the checkout tree — entry scan roots are inside
    // `checkout_dir`, and the scanner does not skip arbitrary dot-dirs,
    // so an in-tree cache would inflate `files_total` on reruns.
    let cache_dir = checkout_dir
        .parent()
        .map(|p| p.join(".strata-corpus-cache"))
        .unwrap_or_else(|| checkout_dir.join(".strata-cache"));
    let cache = ContentCache::open(&cache_dir).ok();

    if let Some(dir) = &opts.baselines_dir {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create baselines dir {}: {e}", dir.display()))?;
    }
    if let Some(dir) = &opts.results_dir {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create results dir {}: {e}", dir.display()))?;
    }

    let enabled: Vec<&CorpusEntry> = manifest
        .enabled()
        .filter(|e| {
            opts.only.is_empty() || opts.only.iter().any(|n| n.eq_ignore_ascii_case(&e.project))
        })
        .collect();

    let rss_limit = opts.max_rss_mb.filter(|&mb| mb > 0);
    let fingerprint = options_fingerprint(opts);
    let resume_dir = if opts.resume {
        opts.results_dir.as_deref()
    } else {
        None
    };
    let mut entries: Vec<EntryRun> = Vec::with_capacity(enabled.len());
    for (i, entry) in enabled.iter().enumerate() {
        // `--resume`: reuse a prior `ok` result for this entry —
        // baseline deltas and the result file are still refreshed by
        // `finish_entry` so the report reflects the current baselines.
        if let Some(dir) = resume_dir {
            if let Some(mut run) = prior_result(dir, entry, &fingerprint) {
                run.previous_baseline = None;
                run.baseline_delta = None;
                finish_entry(&mut run, opts);
                if let Some(cb) = on_entry.as_deref_mut() {
                    cb(&run);
                }
                entries.push(run);
                continue;
            }
        }
        // Memory guard (4.3 resource limits): the peak-RSS high-water
        // mark never decreases, so once it crosses the limit every
        // remaining entry would run under the same pressure — skip
        // them with an explicit status instead of risking an OOM kill.
        if let Some(limit_mb) = rss_limit {
            if let Some(rss) = peak_memory_bytes() {
                if rss > limit_mb * 1024 * 1024 {
                    let reason = format!(
                        "peak RSS {} MiB exceeds --max-rss-mb {}",
                        rss / (1024 * 1024),
                        limit_mb
                    );
                    for e in &enabled[i..] {
                        let mut run = skipped_run(e, reason.clone());
                        finish_entry(&mut run, opts);
                        if let Some(cb) = on_entry.as_deref_mut() {
                            cb(&run);
                        }
                        entries.push(run);
                    }
                    break;
                }
            }
        }
        let mut run = run_entry(entry, &manifest_dir, &checkout_dir, opts, cache.as_ref());
        finish_entry(&mut run, opts);
        if let Some(cb) = on_entry.as_deref_mut() {
            cb(&run);
        }
        entries.push(run);
    }

    Ok(CorpusRunReport {
        manifest: manifest_path.display().to_string(),
        checkout_dir: checkout_dir.display().to_string(),
        entries,
    })
}

/// Post-run bookkeeping for one finished entry: load the prior
/// baseline, compute deltas, persist the new baseline file, and write
/// the per-entry result file — all per entry so an interrupted run
/// keeps completed work (roadmap 4.3 failure recovery).
fn finish_entry(run: &mut EntryRun, opts: &RunOptions) {
    if run.status == "ok" {
        if let Some(dir) = &opts.baselines_dir {
            let path = dir.join(format!("{}.json", slug_for(&run.project)));
            run.previous_baseline = std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<BaselineFile>(&s).ok())
                .map(|b| b.baseline);
            let baseline = run.metrics.as_ref().map(|m| CorpusBaseline {
                files: Some(m.files_total),
                symbols: Some(m.symbols),
                call_edges: m.callgraph.as_ref().map(|c| c.edges),
                resolved_call_edges: m.callgraph.as_ref().map(|c| c.resolved_edges),
                facts: m.dataflow.as_ref().map(|d| d.facts_total),
                runtime_ms: Some(m.runtime_ms),
                memory_bytes: m.memory_bytes,
                cache_hits: Some(m.cache_hits),
                cache_misses: Some(m.cache_misses),
                concept_profiles: m.concepts.as_ref().map(|c| c.profiles),
                concept_classifications: m.concepts.as_ref().map(|c| c.classifications),
                recorded_at: Some(jiff::Timestamp::now().to_string()),
            });
            // Regression deltas (2H/H4): current metrics minus the
            // prior baseline, per metric, `None` where either side is
            // absent.
            if let (Some(prev), Some(b)) = (&run.previous_baseline, &baseline) {
                run.baseline_delta = Some(b.delta_vs(prev));
            }
            if let (Some(b), Some(m)) = (&baseline, run.metrics.clone()) {
                let file = BaselineFile {
                    project: run.project.clone(),
                    revision: run
                        .resolved_revision
                        .clone()
                        .or_else(|| run.revision.clone()),
                    recorded_at: b.recorded_at.clone().unwrap_or_default(),
                    metrics: m,
                    baseline: b.clone(),
                };
                if let Ok(json) = serde_json::to_string_pretty(&file) {
                    let _ = std::fs::write(&path, json);
                }
            }
        }
    }
    if let Some(dir) = &opts.results_dir {
        write_entry_result(dir, run);
    }
}

/// Write `<results_dir>/<project-slug>.json` atomically (temp file +
/// rename) so a crash mid-write never leaves a truncated result.
fn write_entry_result(dir: &Path, run: &EntryRun) {
    let path = dir.join(format!("{}.json", slug_for(&run.project)));
    let tmp = dir.join(format!(".{}.json.tmp", slug_for(&run.project)));
    if let Ok(json) = serde_json::to_string_pretty(run) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// An `EntryRun` for an entry that never ran because the run aborted
/// early (e.g. the `--max-rss-mb` guard).
fn skipped_run(entry: &CorpusEntry, reason: String) -> EntryRun {
    EntryRun {
        project: entry.project.clone(),
        revision: entry.revision.clone(),
        resolved_revision: None,
        source: entry_source(entry),
        checkout: String::new(),
        status: "skipped".to_string(),
        error: Some(reason),
        metrics: None,
        previous_baseline: None,
        baseline_delta: None,
        options_fingerprint: String::new(),
    }
}

/// Render a [`BaselineDelta`] as a compact ` name=±N` suffix for the
/// `corpus run` text report (roadmap 2H/H4). Metrics absent on either
/// side are omitted; an all-`None` delta renders empty.
pub fn format_baseline_delta(d: &BaselineDelta) -> String {
    let mut parts = Vec::new();
    let mut push = |name: &str, v: Option<i64>| {
        if let Some(v) = v {
            parts.push(format!("{name}={v:+}"));
        }
    };
    push("files", d.files);
    push("symbols", d.symbols);
    push("call_edges", d.call_edges);
    push("resolved", d.resolved_call_edges);
    push("facts", d.facts);
    push("cache_hits", d.cache_hits);
    push("cache_misses", d.cache_misses);
    push("concept_profiles", d.concept_profiles);
    push("classifications", d.concept_classifications);
    push("runtime_ms", d.runtime_ms);
    if let Some(mb) = d.memory_bytes {
        parts.push(format!("memory={:+.1}MiB", mb as f64 / (1 << 20) as f64));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" vs-base: {}", parts.join(" "))
    }
}

/// Render one entry's text report line (metrics summary or error).
/// Shared by the streamed progress callback and kept stable for
/// `corpus run` text output.
pub fn format_entry_line(e: &EntryRun) -> String {
    match &e.metrics {
        Some(m) => {
            let langs = m
                .files_by_language
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" ");
            let cg = m
                .callgraph
                .as_ref()
                .map(|c| format!(" edges={}/{} resolved", c.resolved_edges, c.edges))
                .unwrap_or_default();
            let df = m
                .dataflow
                .as_ref()
                .map(|d| format!(" dfacts={}", d.facts_total))
                .unwrap_or_default();
            let cc = m
                .concepts
                .as_ref()
                .map(|c| {
                    format!(
                        " verdicts={}",
                        c.verdicts
                            .iter()
                            .map(|(k, v)| format!("{k}:{v}"))
                            .collect::<Vec<_>>()
                            .join(",")
                    )
                })
                .unwrap_or_default();
            let delta = e
                .baseline_delta
                .as_ref()
                .map(format_baseline_delta)
                .unwrap_or_default();
            format!(
                "  {:<18} {:<7} {:<5} files={} [{}] symbols={} calls={} parse_err={}/{} runtime={}ms{}{}{}{}",
                e.project,
                e.status,
                e.checkout,
                m.files_total,
                langs,
                m.symbols,
                m.call_sites,
                m.parse_errors,
                m.files_with_parse_errors,
                m.runtime_ms,
                cg,
                df,
                cc,
                delta,
            )
        }
        None => format!(
            "  {:<18} {:<7} {:<5} {}: {}",
            e.project,
            e.status,
            e.checkout,
            e.status,
            e.error.as_deref().unwrap_or("unknown")
        ),
    }
}

/// Filesystem slug matching [`CorpusEntry::slug`] for report rows.
fn slug_for(project: &str) -> String {
    CorpusEntry {
        project: project.to_string(),
        repo: None,
        path: None,
        revision: None,
        license: None,
        languages: vec![],
        build_systems: vec![],
        subdir: None,
        exclusions: vec![],
        expected_capabilities: vec![],
        known_limitations: vec![],
        enabled: true,
        baseline: None,
    }
    .slug()
}

/// On-disk baseline file format (`<baselines>/<slug>.json`).
#[derive(Debug, Serialize, serde::Deserialize)]
struct BaselineFile {
    project: String,
    revision: Option<String>,
    recorded_at: String,
    metrics: EntryMetrics,
    baseline: CorpusBaseline,
}

/// Run one manifest entry end to end.
fn run_entry(
    entry: &CorpusEntry,
    manifest_dir: &Path,
    checkout_dir: &Path,
    opts: &RunOptions,
    cache: Option<&ContentCache>,
) -> EntryRun {
    let mut run = EntryRun {
        project: entry.project.clone(),
        revision: entry.revision.clone(),
        resolved_revision: None,
        source: entry_source(entry),
        checkout: String::new(),
        status: "error".to_string(),
        error: None,
        metrics: None,
        previous_baseline: None,
        baseline_delta: None,
        options_fingerprint: options_fingerprint(opts),
    };

    // Resolve the scan root.
    let (mut root, checkout_kind) = match (&entry.repo, &entry.path) {
        (Some(repo), _) => {
            let rev = entry
                .revision
                .as_deref()
                .map(str::trim)
                .filter(|r| !r.is_empty());
            match rev {
                Some(rev) => match ensure_checkout(repo, rev, checkout_dir, entry) {
                    Ok((dir, sha)) => {
                        run.resolved_revision = Some(sha);
                        (dir, "git")
                    }
                    Err(e) => {
                        run.error = Some(e);
                        return run;
                    }
                },
                None => {
                    run.error = Some("repo entry has no pinned revision".to_string());
                    return run;
                }
            }
        }
        (None, Some(path)) => {
            let dir = manifest_dir.join(path);
            if !dir.is_dir() {
                run.error = Some(format!("local path '{}' does not exist", path));
                return run;
            }
            run.resolved_revision = git_head(&dir);
            (dir, "local")
        }
        (None, None) => {
            run.error = Some("entry has neither repo nor path".to_string());
            return run;
        }
    };
    run.checkout = checkout_kind.to_string();
    if let Some(sub) = &entry.subdir {
        root = root.join(sub);
        if !root.is_dir() {
            run.error = Some(format!("subdir '{sub}' does not exist"));
            return run;
        }
    }

    let metrics = match collect_metrics(entry, &root, opts, cache) {
        Ok(m) => m,
        Err(e) => {
            run.error = Some(e);
            return run;
        }
    };
    run.status = "ok".to_string();
    run.metrics = Some(metrics);
    run
}

/// Check out `repo` at `rev` under `checkout_dir/<slug>`, cloning on
/// first use. Returns the checkout dir and resolved HEAD sha.
fn ensure_checkout(
    repo: &str,
    rev: &str,
    checkout_dir: &Path,
    entry: &CorpusEntry,
) -> Result<(PathBuf, String), String> {
    let dir = checkout_dir.join(entry.slug());
    if !dir.join(".git").exists() {
        if dir.exists() {
            // Stale partial checkout: remove and reclone.
            let _ = std::fs::remove_dir_all(&dir);
        }
        let slug = entry.slug();
        git(
            &["clone", "--filter=blob:none", repo, &slug],
            Some(checkout_dir),
        )
        .or_else(|_| git(&["clone", repo, &slug], Some(checkout_dir)))
        .map_err(|e| format!("git clone {repo}: {e}"))?;
    }
    // Ensure the pinned revision is present, then detach HEAD.
    if git(
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
        Some(&dir),
    )
    .is_err()
    {
        git(&["fetch", "--depth", "1", "origin", rev], Some(&dir))
            .map_err(|e| format!("git fetch {rev}: {e}"))?;
    }
    git(&["checkout", "--detach", rev], Some(&dir))
        .map_err(|e| format!("git checkout {rev}: {e}"))?;
    let sha = git(&["rev-parse", "HEAD"], Some(&dir)).unwrap_or_else(|_| rev.to_string());
    Ok((dir, sha.trim().to_string()))
}

/// Run `git <args>` with `cwd` as the working directory; returns
/// trimmed stdout or the stderr message.
fn git(args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// `git rev-parse HEAD` for a local checkout, when it is a repo.
fn git_head(dir: &Path) -> Option<String> {
    git(&["rev-parse", "HEAD"], Some(dir)).ok()
}

/// Per-file semantic-extraction counts — the parallel half of the
/// `entities` stage in [`collect_metrics`].
#[derive(Default)]
struct SemanticFileMetrics {
    parsed: bool,
    cache_hit: bool,
    symbols: u64,
    imports: u64,
    call_sites: u64,
    parse_errors: u64,
    had_parse_errors: bool,
}

/// Collect scan/semantic/call-graph/data-flow metrics for one entry
/// root. Stage timings are recorded per phase.
fn collect_metrics(
    entry: &CorpusEntry,
    root: &Path,
    opts: &RunOptions,
    cache: Option<&ContentCache>,
) -> Result<EntryMetrics, String> {
    let total_start = Instant::now();
    // Snapshot cache counters up front; the delta at the end is this
    // entry's per-kind hit/miss profile (the cache is shared across
    // entries and clones share the same counters).
    let cache_before = cache.map(|c| c.stats());
    let mut metrics = EntryMetrics {
        root: entry.subdir.clone().unwrap_or_else(|| ".".to_string()),
        ..Default::default()
    };

    // --- scan ---
    let trace = std::env::var_os("STRATA_CORPUS_TRACE").is_some();
    let t = Instant::now();
    let excludes = entry.excludes_matcher(root);
    let scan_opts = ScanOptions {
        excludes: Some(&excludes),
        ..Default::default()
    };
    let repo = scan::scan_repository_opts(root, &scan_opts).map_err(|e| e.to_string())?;
    if trace {
        eprintln!("[corpus] scan: {:?}", t.elapsed());
    }
    metrics
        .stages_ms
        .insert("scan".into(), t.elapsed().as_millis() as u64);
    metrics.files_total = repo.files.len() as u64;
    metrics.scan_warnings = repo.warnings.len() as u64;
    for f in &repo.files {
        *metrics
            .files_by_language
            .entry(f.language.name().to_string())
            .or_insert(0) += 1;
        if f.generated {
            metrics.generated_files += 1;
        }
    }

    // --- semantic extraction (entities pass, no fact store) ---
    let t = Instant::now();
    // Per-file lowering runs in parallel; counters merge serially in
    // scan order so metrics stay deterministic (roadmap 4.1 rayon
    // contract).
    let per_file: Vec<SemanticFileMetrics> = repo
        .files
        .par_iter()
        .map(|f| {
            let Some((sf, diags, hit)) =
                semantic_file_and_diagnostics_cached_hit(&f.absolute_path, f.language, cache)
            else {
                return SemanticFileMetrics::default();
            };
            SemanticFileMetrics {
                parsed: true,
                cache_hit: hit,
                symbols: sf.symbols.len() as u64,
                imports: sf.imports.len() as u64,
                call_sites: sf.calls.iter().map(|c| c.calls.len()).sum::<usize>() as u64,
                parse_errors: diags.len() as u64,
                had_parse_errors: !diags.is_empty(),
            }
        })
        .collect();
    if trace {
        eprintln!("[corpus] entities: {:?}", t.elapsed());
    }
    for m in per_file {
        if !m.parsed {
            continue;
        }
        if cache.is_some() {
            if m.cache_hit {
                metrics.cache_hits += 1;
            } else {
                metrics.cache_misses += 1;
            }
        }
        metrics.files_parsed += 1;
        metrics.symbols += m.symbols;
        metrics.imports += m.imports;
        metrics.call_sites += m.call_sites;
        metrics.parse_errors += m.parse_errors;
        if m.had_parse_errors {
            metrics.files_with_parse_errors += 1;
        }
    }
    metrics
        .stages_ms
        .insert("entities".into(), t.elapsed().as_millis() as u64);

    // --- call graph (opt-in) ---
    if opts.with_callgraph {
        let t = Instant::now();
        metrics.callgraph = Some(collect_callgraph(&repo.files, cache));
        if trace {
            eprintln!("[corpus] callgraph: {:?}", t.elapsed());
        }
        metrics
            .stages_ms
            .insert("callgraph".into(), t.elapsed().as_millis() as u64);
    }

    // --- data-flow analyses (opt-in) ---
    if opts.with_dataflow {
        let t = Instant::now();
        metrics.dataflow = Some(collect_dataflow(&repo.files, cache));
        if trace {
            eprintln!("[corpus] dataflow: {:?}", t.elapsed());
        }
        metrics
            .stages_ms
            .insert("dataflow".into(), t.elapsed().as_millis() as u64);
    }

    // --- concept classification distribution (opt-in) ---
    if opts.with_concepts {
        let t = Instant::now();
        metrics.concepts = Some(collect_concepts(root, cache)?);
        if trace {
            eprintln!("[corpus] concepts: {:?}", t.elapsed());
        }
        metrics
            .stages_ms
            .insert("concepts".into(), t.elapsed().as_millis() as u64);
    }

    if let (Some(before), Some(c)) = (cache_before, cache) {
        let after = c.stats();
        for (kind, a) in after {
            let b = before.get(&kind).copied().unwrap_or_default();
            let hits = a.hits - b.hits;
            let misses = a.misses - b.misses;
            if hits > 0 || misses > 0 {
                metrics
                    .cache_kinds
                    .insert(kind, strata_core::cache::CacheKindStats { hits, misses });
            }
        }
    }
    metrics.runtime_ms = total_start.elapsed().as_millis() as u64;
    metrics.memory_bytes = peak_memory_bytes();
    Ok(metrics)
}

/// Union call graphs from a bounded set of per-language entry seeds.
/// With a content cache, each seed's project graph is reused across
/// runs (`calls` artifact kind, roadmap 4.1).
fn collect_callgraph(files: &[scan::FileEntry], cache: Option<&ContentCache>) -> CallgraphMetrics {
    let mut out = CallgraphMetrics::default();
    let mut functions = std::collections::BTreeSet::new();
    // Dedup key -> resolved flag; overlapping seeds (same package
    // reached via two entry files) would otherwise double-count.
    let mut edges: std::collections::BTreeMap<(String, String, usize, usize, String), bool> =
        std::collections::BTreeMap::new();

    // Build each seed's project graph in parallel (ordered collect);
    // merging stays serial in seed order so metrics are deterministic
    // (roadmap 4.1 rayon contract).
    let graphs: Vec<Result<strata_frontends::callgraph::CallGraph, String>> =
        callgraph_seeds(files)
            .par_iter()
            .map(|seed| {
                let trace = std::env::var_os("STRATA_CORPUS_TRACE").is_some();
                let start = trace.then(std::time::Instant::now);
                let result = match cache {
                    Some(c) => crate::calls::cached_call_graph(c, seed),
                    None => crate::calls::build_call_graph(seed),
                }
                .map_err(|e| e.to_string());
                if let Some(start) = start {
                    eprintln!("[callgraph] seed {}: {:?}", seed.display(), start.elapsed());
                }
                result
            })
            .collect();
    out.seeds = graphs.len() as u64;
    for graph in graphs {
        match graph {
            Ok(g) => {
                out.seeds_ok += 1;
                functions.extend(g.functions);
                for e in g.edges {
                    edges.insert(
                        (
                            e.caller_file.display().to_string(),
                            e.caller.clone(),
                            e.row,
                            e.col,
                            e.callee_text.clone(),
                        ),
                        e.callee.is_some(),
                    );
                }
            }
            Err(e) => {
                if out.first_seed_error.is_none() {
                    out.first_seed_error = Some(e);
                }
            }
        }
    }
    out.edges = edges.len() as u64;
    out.resolved_edges = edges.values().filter(|r| **r).count() as u64;
    out.unresolved_edges = out.edges - out.resolved_edges;
    out.functions = functions.len() as u64;
    out
}

/// Pick project-loader seeds per language, preferring conventional
/// entry-point filenames and spreading across directories so distinct
/// packages/crates are covered. Seed caps differ by loader scope:
/// Go projects resolve to the whole module from any seed (few seeds
/// needed), while Python/C/JS/TS/Java loaders cover the seed's directory
/// subtree and Rust follows `mod` declarations from crate roots.
pub(crate) fn callgraph_seeds(files: &[scan::FileEntry]) -> Vec<PathBuf> {
    const MAX_SEEDS: usize = 8;
    const MAX_GO_SEEDS: usize = 2;
    const PREFERRED: &[&str] = &[
        "main.rs",
        "lib.rs",
        "mod.rs",
        "build.rs",
        "main.go",
        "main.py",
        "__main__.py",
        "index.ts",
        "index.js",
        "main.c",
        "main.cpp",
    ];

    let mut by_lang: BTreeMap<String, Vec<&scan::FileEntry>> = BTreeMap::new();
    for f in files {
        match f.language {
            Language::Rust
            | Language::Python
            | Language::Go
            | Language::C
            | Language::Cpp
            | Language::JavaScript
            | Language::TypeScript
            | Language::Java => {
                by_lang
                    .entry(f.language.name().to_string())
                    .or_default()
                    .push(f);
            }
            _ => {}
        }
    }

    let mut seeds = Vec::new();
    for (lang, group) in by_lang {
        let cap = if lang == "Go" {
            MAX_GO_SEEDS
        } else {
            MAX_SEEDS
        };
        // Shallowest directories first: recursive directory loaders
        // cover a seed's whole subtree, so shallow seeds subsume deep
        // ones and maximize coverage per seed.
        let mut sorted: Vec<&scan::FileEntry> = group;
        sorted.sort_by(|a, b| {
            let da = a.path.matches('/').count();
            let db = b.path.matches('/').count();
            da.cmp(&db).then_with(|| a.path.cmp(&b.path))
        });
        let mut chosen: Vec<&scan::FileEntry> = Vec::new();
        // Project keys already covered: Go seeds collapse to their
        // `go.mod` module root (any seed loads the whole module), and
        // recursive directory loaders (Python/JS/TS) make seeds inside
        // an already-chosen directory redundant.
        let mut covered_roots: Vec<PathBuf> = Vec::new();
        let mut covered_dirs: Vec<String> = Vec::new();

        // Pass 1: preferred entry-point names.
        for f in &sorted {
            let name = Path::new(&f.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if PREFERRED.contains(&name.as_str()) {
                try_add_seed(
                    f,
                    lang.as_str(),
                    cap,
                    &mut chosen,
                    &mut covered_roots,
                    &mut covered_dirs,
                );
            }
        }
        // Pass 2: remaining files in path order.
        for f in &sorted {
            try_add_seed(
                f,
                lang.as_str(),
                cap,
                &mut chosen,
                &mut covered_roots,
                &mut covered_dirs,
            );
        }
        seeds.extend(chosen.into_iter().map(|f| f.absolute_path.clone()));
    }
    seeds
}

/// Attempt to add `f` as a call-graph seed, respecting the per-
/// language coverage dedup described in [`callgraph_seeds`].
fn try_add_seed<'a>(
    f: &'a scan::FileEntry,
    lang: &str,
    cap: usize,
    chosen: &mut Vec<&'a scan::FileEntry>,
    covered_roots: &mut Vec<PathBuf>,
    covered_dirs: &mut Vec<String>,
) {
    if chosen.len() >= cap {
        return;
    }
    let dir = f
        .absolute_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    if lang == "Go" {
        // Module-scoped loader: dedupe by `go.mod` root.
        let root = go_module_root(&dir).unwrap_or_else(|| dir.clone());
        if covered_roots.contains(&root) {
            return;
        }
        covered_roots.push(root);
    } else if matches!(lang, "Python" | "JavaScript" | "TypeScript" | "Java") {
        // Recursive dir loaders: a seed's project covers its whole
        // subtree, so skip dirs inside an already-covered dir.
        let rel = dir_key(&dir);
        if covered_dirs
            .iter()
            .any(|c| rel == *c || rel.starts_with(&format!("{c}/")))
        {
            return;
        }
        covered_dirs.push(rel);
    } else {
        // C/C++/Rust: sibling/include or `mod`-tree scoped — dedupe
        // identical parent dirs only.
        let rel = dir_key(&dir);
        if covered_dirs.contains(&rel) {
            return;
        }
        covered_dirs.push(rel);
    }
    chosen.push(f);
}

/// Directory key for coverage dedup (canonicalized when possible).
fn dir_key(dir: &Path) -> String {
    dir.canonicalize()
        .unwrap_or_else(|_| dir.to_path_buf())
        .display()
        .to_string()
}

/// Walk upward from `dir` to the nearest `go.mod`, returning its
/// directory (the module root the Go project loader resolves to).
fn go_module_root(dir: &Path) -> Option<PathBuf> {
    let mut cur = Some(dir);
    while let Some(d) = cur {
        if d.join("go.mod").is_file() {
            return Some(d.to_path_buf());
        }
        cur = d.parent();
    }
    None
}

/// Lower every parseable file to CFGs and run all data-flow analyses,
/// recording per-analysis fact counts. Per-file compute (cache lookup,
/// parse + CFG lowering, and the analysis set) runs in parallel;
/// counts merge serially in scan order (roadmap 4.1 rayon contract).
fn collect_dataflow(files: &[scan::FileEntry], cache: Option<&ContentCache>) -> DataflowMetrics {
    let per_file: Vec<DataflowMetrics> = files
        .par_iter()
        .map(|f| collect_file_dataflow(f, cache))
        .collect();
    let mut out = DataflowMetrics::default();
    for m in per_file {
        out.graphs += m.graphs;
        for (analysis, count) in m.facts_by_analysis {
            *out.facts_by_analysis.entry(analysis).or_insert(0) += count;
        }
    }
    out.facts_total = out.facts_by_analysis.values().sum();
    out
}

/// Data-flow fact counts for one scanned file — the parallel half of
/// [`collect_dataflow`].
fn collect_file_dataflow(f: &scan::FileEntry, cache: Option<&ContentCache>) -> DataflowMetrics {
    let mut out = DataflowMetrics::default();
    for g in cached_cfg_graphs(f, cache) {
        out.graphs += 1;
        *out.facts_by_analysis
            .entry("reaching-definitions".to_string())
            .or_insert(0) += dataflow::reaching_definitions(&g).len() as u64;
        *out.facts_by_analysis
            .entry("liveness".to_string())
            .or_insert(0) += dataflow::liveness(&g).len() as u64;
        *out.facts_by_analysis
            .entry("dead-stores".to_string())
            .or_insert(0) += dataflow::dead_stores(&g).len() as u64;
        *out.facts_by_analysis
            .entry("use-def-chains".to_string())
            .or_insert(0) += dataflow::use_def_chains(&g).len() as u64;
        *out.facts_by_analysis
            .entry("available-variables".to_string())
            .or_insert(0) += dataflow::available_variables(&g).len() as u64;
        *out.facts_by_analysis
            .entry("available-definitions".to_string())
            .or_insert(0) += dataflow::available_definitions(&g).len() as u64;
        *out.facts_by_analysis
            .entry("available-expressions".to_string())
            .or_insert(0) += dataflow::available_expressions(&g).len() as u64;
        *out.facts_by_analysis
            .entry("constant-propagation".to_string())
            .or_insert(0) += dataflow::constant_propagation(&g).len() as u64;
        *out.facts_by_analysis
            .entry("unused-variables".to_string())
            .or_insert(0) += dataflow::unused_variables(&g).len() as u64;
        *out.facts_by_analysis
            .entry("unreachable-blocks".to_string())
            .or_insert(0) += dataflow::unreachable_blocks(&g).len() as u64;
        *out.facts_by_analysis
            .entry("branch-pruning".to_string())
            .or_insert(0) += dataflow::branch_pruning(&g).len() as u64;
        *out.facts_by_analysis
            .entry("interval-analysis".to_string())
            .or_insert(0) += dataflow::interval_analysis(&g).len() as u64;
    }
    out
}

/// Classify the entry's entities against the concept catalog and
/// record the verdict distribution (2H/H3). Definition resolution
/// mirrors `strata concepts`: builtins plus `[concepts] paths` /
/// `disable` from the discovered `strata.toml`. Corpus `exclusions`
/// are not applied to this pass — the metric covers the
/// config-scoped project, which may include files the scan metrics
/// excluded.
fn collect_concepts(root: &Path, cache: Option<&ContentCache>) -> Result<ConceptMetrics, String> {
    let mut ctx = crate::concepts::load_context(root)
        .map_err(|e| format!("load concept context {}: {e}", root.display()))?;
    if let Some(c) = cache {
        ctx.set_cache(c.clone());
    }
    let cfg = ctx.config.as_ref();
    let disabled: &[String] = cfg.map(|c| c.concept_disable.as_slice()).unwrap_or(&[]);
    let paths: Vec<PathBuf> = cfg
        .map(|c| c.concept_definition_paths())
        .unwrap_or_default();
    let defs = crate::concepts::load_definitions_filtered(&paths, disabled)
        .map_err(|e| format!("load concept definitions: {e}"))?;
    let profiles =
        crate::concepts::build_profiles(&ctx, &crate::concepts::DataflowEvidence::default());
    let classify_start = std::env::var_os("STRATA_CORPUS_TRACE")
        .is_some()
        .then(std::time::Instant::now);
    let classifications = strata_core::concepts::classify(&defs, &profiles);
    if let Some(start) = classify_start {
        eprintln!("[concepts] classify: {:?}", start.elapsed());
    }
    let mut out = ConceptMetrics {
        profiles: profiles.len() as u64,
        classifications: classifications.len() as u64,
        ..Default::default()
    };
    for c in &classifications {
        *out.verdicts
            .entry(c.verdict.as_str().to_string())
            .or_insert(0) += 1;
    }
    Ok(out)
}

/// CFG graphs for one file through the `graphs` cache artifact when
/// `cache` is set (roadmap 4.1) — repeat corpus runs skip parse + CFG
/// lowering. Cached entries store agnostic variants; corpus metrics
/// never read them, and the corpus cache dir is disjoint from any
/// `strata dataflow --cache` dir so variant-carrying entries are never
/// mixed in.
fn cached_cfg_graphs(f: &scan::FileEntry, cache: Option<&ContentCache>) -> Vec<FunctionGraph> {
    let fallback = || cfg_graphs(&f.absolute_path, f.language);
    let Some(cache) = cache else {
        return fallback();
    };
    let (Ok(bytes), Some(name)) = (
        std::fs::read(&f.absolute_path),
        f.absolute_path.file_name().and_then(|n| n.to_str()),
    ) else {
        return fallback();
    };
    let key = ContentCache::graphs_key(f.language.name(), name, &bytes);
    if let Some((_, graphs)) = cache.get_graphs(&key) {
        return graphs.into_iter().map(|(g, _)| g).collect();
    }
    let graphs = fallback();
    // Best-effort write; variants are stored agnostic (unused here).
    let _ = cache.put_graphs(
        &key,
        false,
        &graphs
            .iter()
            .map(|g| (g.clone(), strata_core::variant::Variant::agnostic()))
            .collect::<Vec<_>>(),
    );
    graphs
}

/// Lower one file to CFG graphs for the supported languages.
/// Compile-command defines are not applied (metrics measure coverage,
/// not per-variant precision).
fn cfg_graphs(abs: &Path, language: Language) -> Vec<FunctionGraph> {
    use strata_frontends::{c, cpp, go, java, js, python, rust, ts};
    match language {
        Language::Rust => rust::RustFile::parse(abs)
            .map(|f| rust::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::Python => python::PythonFile::parse(abs)
            .map(|f| python::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::Go => go::GoFile::parse(abs)
            .map(|f| go::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::C => c::CFile::parse(abs)
            .map(|f| c::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::Cpp => cpp::CppFile::parse(abs)
            .map(|f| cpp::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::JavaScript => js::JsFile::parse(abs)
            .map(|f| js::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::Java => java::JavaFile::parse(abs)
            .map(|f| java::cfg::function_graphs(&f))
            .unwrap_or_default(),
        Language::TypeScript => ts::TsFile::parse(abs)
            .map(|f| ts::cfg::function_graphs(&f))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Peak resident set size in bytes (Linux `/proc/self/status`), or
/// `None` on other platforms.
fn peak_memory_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_collects_metrics_for_path_entry() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let manifest_path =
            std::env::temp_dir().join(format!("strata-corpus-test-{}.toml", std::process::id()));
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();
        let report = run(&manifest_path, &RunOptions::default()).unwrap();
        std::fs::remove_file(&manifest_path).ok();

        assert_eq!(report.entries.len(), 1);
        let e = &report.entries[0];
        assert_eq!(e.status, "ok", "error: {:?}", e.error);
        assert_eq!(e.checkout, "local");
        let m = e.metrics.as_ref().unwrap();
        assert!(m.files_total > 0);
        assert!(m.symbols > 0);
        assert_eq!(m.files_parsed, m.files_total);
    }

    #[test]
    fn run_measures_java_callgraph_seeds() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/java-sample")
            .canonicalize()
            .unwrap();
        let manifest_path =
            std::env::temp_dir().join(format!("strata-corpus-java-{}.toml", std::process::id()));
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"java-sample\"\npath = \"{}\"\nlanguages = [\"java\"]\n",
                fixture.display()
            ),
        )
        .unwrap();
        let report = run(
            &manifest_path,
            &RunOptions {
                with_callgraph: true,
                with_dataflow: true,
                ..Default::default()
            },
        )
        .unwrap();
        std::fs::remove_file(&manifest_path).ok();

        let m = report.entries[0].metrics.as_ref().unwrap();
        let cg = m.callgraph.as_ref().expect("callgraph metrics");
        assert!(cg.seeds > 0, "expected Java call-graph seeds");
        assert!(cg.edges > 0, "expected Java call edges");
        let df = m.dataflow.as_ref().expect("dataflow metrics");
        assert!(df.graphs > 0, "expected Java CFG graphs");
        assert!(df.facts_total > 0, "expected Java data-flow facts");
    }

    #[test]
    fn collect_metrics_counts_cache_hits_and_concepts() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let entry = CorpusEntry {
            project: "c-sample".to_string(),
            repo: None,
            path: Some(fixture.display().to_string()),
            revision: None,
            license: None,
            languages: vec!["c".to_string()],
            build_systems: vec![],
            subdir: None,
            exclusions: vec![],
            expected_capabilities: vec![],
            known_limitations: vec![],
            enabled: true,
            baseline: None,
        };
        let cache_dir = std::env::temp_dir().join(format!(
            "strata-corpus-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cache = ContentCache::open(&cache_dir).unwrap();
        let opts = RunOptions {
            with_concepts: true,
            ..Default::default()
        };

        let first = collect_metrics(&entry, &fixture, &opts, Some(&cache)).unwrap();
        assert_eq!(first.cache_hits, 0);
        assert_eq!(first.cache_misses, first.files_parsed);
        let second = collect_metrics(&entry, &fixture, &opts, Some(&cache)).unwrap();
        assert_eq!(second.cache_hits, second.files_parsed);
        assert_eq!(second.cache_misses, 0);

        let concepts = first.concepts.as_ref().expect("concept metrics");
        assert!(concepts.profiles > 0);
        assert!(concepts.classifications > 0);
        assert!(!concepts.verdicts.is_empty());
        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn collect_callgraph_reports_first_seed_error() {
        let missing = PathBuf::from("/definitely/missing-corpus-seed.py");
        let files = vec![scan::FileEntry {
            path: "missing.py".to_string(),
            absolute_path: missing,
            language: Language::Python,
            size_bytes: 0,
            generated: false,
        }];

        let metrics = collect_callgraph(&files, None);
        assert_eq!(metrics.seeds, 1);
        assert_eq!(metrics.seeds_ok, 0);
        let value = serde_json::to_value(&metrics).unwrap();
        let error = value
            .get("first_seed_error")
            .and_then(serde_json::Value::as_str)
            .expect("callgraph metrics should carry the first seed error");
        assert!(
            error.contains("missing-corpus-seed.py") || error.contains("No such file"),
            "unexpected seed error: {error}"
        );
    }

    #[test]
    fn run_reports_baseline_deltas_on_second_run() {
        // Roadmap 2H/H4: the first `--baselines` run records a
        // baseline; the second loads it and reports per-metric
        // deltas on the entry.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let tag = format!(
            "strata-corpus-baseline-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let manifest_path = std::env::temp_dir().join(format!("{tag}.toml"));
        let baselines_dir = std::env::temp_dir().join(&tag);
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();
        let opts = RunOptions {
            baselines_dir: Some(baselines_dir.clone()),
            ..Default::default()
        };

        let first = run(&manifest_path, &opts).unwrap();
        assert!(first.entries[0].baseline_delta.is_none());
        let second = run(&manifest_path, &opts).unwrap();
        std::fs::remove_file(&manifest_path).ok();
        let _ = std::fs::remove_dir_all(&baselines_dir);

        let delta = second.entries[0]
            .baseline_delta
            .as_ref()
            .expect("second run reports baseline deltas");
        // Same fixture, same scanner: deterministic counters do not
        // move; runtime may.
        assert_eq!(delta.files, Some(0));
        assert_eq!(delta.symbols, Some(0));
        assert!(delta.runtime_ms.is_some());
    }

    #[test]
    #[cfg(unix)]
    fn run_marks_unreadable_scan_root_as_entry_error() {
        use std::os::unix::fs::PermissionsExt;

        let tag = format!(
            "strata-corpus-unreadable-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(&tag);
        let root = dir.join("project");
        std::fs::create_dir_all(&root).unwrap();
        let manifest_path = dir.join("manifest.toml");
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"unreadable\"\npath = \"{}\"\n",
                root.display()
            ),
        )
        .unwrap();

        // Execute-only directory: metadata/stat succeeds, read_dir fails.
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o111)).unwrap();
        let report = run(&manifest_path, &RunOptions::default()).unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        let e = &report.entries[0];
        assert_eq!(e.status, "error");
        assert!(e.error.is_some(), "expected scan error details");
        assert!(e.metrics.is_none());
    }

    #[test]
    fn run_marks_concept_definition_failures_as_entry_errors() {
        let tag = format!(
            "strata-corpus-badconcepts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(&tag);
        let root = dir.join("project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("strata.toml"),
            "[concepts]\npaths = [\"missing-defs\"]\n",
        )
        .unwrap();
        std::fs::write(root.join("main.py"), "print('x')\n").unwrap();
        let manifest_path = dir.join("manifest.toml");
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"bad-concepts\"\npath = \"{}\"\nlanguages = [\"python\"]\n",
                root.display()
            ),
        )
        .unwrap();

        let report = run(
            &manifest_path,
            &RunOptions {
                with_concepts: true,
                ..Default::default()
            },
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        let e = &report.entries[0];
        assert_eq!(e.status, "error");
        assert!(e.error.is_some(), "expected concept load error details");
        assert!(e.metrics.is_none());
    }

    #[test]
    fn run_reports_missing_path_entry() {
        let manifest_path = std::env::temp_dir().join(format!(
            "strata-corpus-test-{}-missing.toml",
            std::process::id()
        ));
        std::fs::write(
            &manifest_path,
            "version = 1\n\n[[entries]]\nproject = \"ghost\"\npath = \"/nonexistent-xyz\"\n",
        )
        .unwrap();
        let report = run(&manifest_path, &RunOptions::default()).unwrap();
        std::fs::remove_file(&manifest_path).ok();
        assert_eq!(report.entries[0].status, "error");
    }

    #[test]
    fn run_writes_per_entry_result_files() {
        // Roadmap 4.3 failure recovery: `--results-dir` persists each
        // entry's result as it finishes so an interrupted run keeps
        // completed entries.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let tag = format!(
            "strata-corpus-results-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let manifest_path = std::env::temp_dir().join(format!("{tag}.toml"));
        let results_dir = std::env::temp_dir().join(&tag);
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();

        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        std::fs::remove_file(&manifest_path).ok();
        let result_file = results_dir.join(format!("{}.json", slug_for("c-sample")));
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&result_file).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&results_dir);

        assert_eq!(report.entries[0].status, "ok");
        assert_eq!(parsed["project"], "c-sample");
        assert_eq!(parsed["status"], "ok");
        assert!(parsed["metrics"].is_object());
    }

    #[test]
    fn run_resume_reuses_ok_results_only() {
        // `--resume`: a stored `ok` result with matching revision +
        // options fingerprint is reused verbatim; `error` results and
        // option changes rerun the entry.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let tag = format!(
            "strata-corpus-resume-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let manifest_path = std::env::temp_dir().join(format!("{tag}.toml"));
        let results_dir = std::env::temp_dir().join(&tag);
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();
        let result_file = results_dir.join(format!("{}.json", slug_for("c-sample")));
        let rewrite_result = |status: &str, symbols: u64| {
            let mut v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&result_file).unwrap()).unwrap();
            v["status"] = serde_json::json!(status);
            if status == "ok" {
                v["metrics"]["symbols"] = serde_json::json!(symbols);
            } else {
                v["metrics"] = serde_json::Value::Null;
                v["error"] = serde_json::json!("prior failure");
            }
            std::fs::write(&result_file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        };

        // Seed an `ok` result, then corrupt its status to `error`:
        // resume must rerun (non-ok results are never reused).
        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.entries[0].status, "ok");
        rewrite_result("error", 0);
        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                resume: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.entries[0].status, "ok", "error result must rerun");
        assert_ne!(
            report.entries[0].metrics.as_ref().unwrap().symbols,
            0,
            "rerun must produce real metrics"
        );

        // An `ok` result with a sentinel metric is reused verbatim.
        rewrite_result("ok", 424242);
        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                resume: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.entries[0].status, "ok");
        assert_eq!(
            report.entries[0].metrics.as_ref().unwrap().symbols,
            424242,
            "matching ok result must be reused"
        );

        // A stored result whose `project` differs (slug collision —
        // `c_sample` and `c-sample` share `<slug>.json`) must not be
        // reused for this entry (AUDIT-CORPUS-003).
        rewrite_result("ok", 424242);
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&result_file).unwrap()).unwrap();
        v["project"] = serde_json::json!("c_sample");
        std::fs::write(&result_file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                resume: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.entries[0].status, "ok");
        assert_ne!(
            report.entries[0].metrics.as_ref().unwrap().symbols,
            424242,
            "project-mismatched result must rerun"
        );

        // A different options fingerprint forces a rerun.
        let report = run(
            &manifest_path,
            &RunOptions {
                results_dir: Some(results_dir.clone()),
                resume: true,
                with_dataflow: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.entries[0].status, "ok");
        assert_ne!(
            report.entries[0].metrics.as_ref().unwrap().symbols,
            424242,
            "options change must rerun the entry"
        );

        std::fs::remove_file(&manifest_path).ok();
        let _ = std::fs::remove_dir_all(&results_dir);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn run_skips_remaining_entries_over_memory_limit() {
        // Roadmap 4.3 resource limits: `--max-rss-mb` below the
        // process's peak RSS skips every entry instead of running
        // under memory pressure.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let manifest_path =
            std::env::temp_dir().join(format!("strata-corpus-rss-{}.toml", std::process::id()));
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();

        let report = run(
            &manifest_path,
            &RunOptions {
                max_rss_mb: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        std::fs::remove_file(&manifest_path).ok();

        let e = &report.entries[0];
        assert_eq!(e.status, "skipped");
        assert!(e.metrics.is_none());
        let err = e.error.as_deref().unwrap_or_default();
        assert!(err.contains("--max-rss-mb"), "unexpected error: {err}");
    }

    #[test]
    fn run_with_progress_reports_each_entry() {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .canonicalize()
            .unwrap();
        let manifest_path = std::env::temp_dir().join(format!(
            "strata-corpus-progress-{}.toml",
            std::process::id()
        ));
        std::fs::write(
            &manifest_path,
            format!(
                "version = 1\n\n[[entries]]\nproject = \"c-sample\"\npath = \"{}\"\nlanguages = [\"c\"]\n",
                fixture.display()
            ),
        )
        .unwrap();

        let mut seen = Vec::new();
        let report = run_with_progress(&manifest_path, &RunOptions::default(), &mut |e| {
            seen.push((e.project.clone(), e.status.clone()));
        })
        .unwrap();
        std::fs::remove_file(&manifest_path).ok();

        assert_eq!(seen, vec![("c-sample".to_string(), "ok".to_string())]);
        assert_eq!(report.entries.len(), 1);
    }
}
