//! `strata findings`: finding-level view and baselines over a fact
//! store (capability catalog X3 first slice —
//! `docs/planning/capability-extensions.md`).
//!
//! Findings are the actionable fact families (`dead_store`,
//! `unused_variable`, `unreachable_block`, `dead_branch`,
//! `tainted_use`, `null_use`, `uninitialized_use`) — see
//! `core::findings` for the identity model. The command has three
//! modes:
//!
//! - list (default): print every finding in the store.
//! - `--record <path>`: write the current findings as a
//!   `strata-findings-baseline/1` JSON file.
//! - `--baseline <path>`: diff current findings against a recorded
//!   baseline; exits `FAILURE` when new findings appear (CI gate).
//! - `--compare <facts.db>`: diff current findings against the findings
//!   of a second live fact store (X3 remainder); same exit semantics.
//! - `--variant-diff`: group findings by the canonical variant each
//!   fact was stored under and report configuration-conditional
//!   findings (capability X6 first slice).
//! - `--base <git-ref>`: materialize a fact store at a git revision —
//!   temporary `git worktree` + `strata analyze` — and diff findings
//!   against it (capability X34 first slice). `--with-dataflow` and
//!   `--with-callgraph` forward the opt-in `analyze` passes so the
//!   base store's finding coverage can match the current store's.
//!   `--definitions`, `--profile`, and `--variant` likewise forward
//!   to the base `analyze` invocation (X34 remainder).

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode};

use strata_core::error::ErrorClass;
use strata_core::fact_store::FactStore;
use strata_core::findings::{
    diff_findings, finding_key, variant_diff, FindingBaseline, FindingKey, VariantDiff,
    FINDING_FACT_TYPES,
};
use strata_core::profiles::AnalysisProfile;
use strata_core::result::{PageInfo, ResultEnvelope};
use strata_core::suppress::{partition_suppressed, MatchFields, Suppression};
use strata_core::variant::Variant;

use crate::{analyze, cli_error, discover_config};

/// Parsed `strata findings` options, produced by the binary's argument
/// parser and consumed by [`run`].
#[derive(Debug, Default)]
pub struct FindingsOptions {
    /// Restrict to these fact types (empty = all finding types).
    pub types: Vec<String>,
    /// Restrict to findings in this function.
    pub function: Option<String>,
    /// Baseline path to write (`--record`).
    pub record: Option<String>,
    /// Baseline path to compare against (`--baseline`).
    pub baseline: Option<String>,
    /// Second fact store to diff findings against (`--compare`, X3).
    pub compare: Option<String>,
    /// Emit a SARIF 2.1.0 log over finding + diagnostic facts
    /// (`--sarif`, capability X4) instead of the text/JSON listing.
    pub sarif: bool,
    /// Report findings grouped by stored variant, flagging
    /// configuration-conditional findings (`--variant-diff`, X6).
    pub variant_diff: bool,
    /// Git ref whose findings to diff against (`--base`, X34): a
    /// temporary worktree + `analyze` produces the base store.
    pub base: Option<String>,
    /// Run dataflow analyses in the base store (`--with-dataflow`,
    /// only valid with `--base`).
    pub with_dataflow: bool,
    /// Run call graphs in the base store (`--with-callgraph`, only
    /// valid with `--base`).
    pub with_callgraph: bool,
    /// Variant for the base `analyze` run (`--variant`, only valid
    /// with `--base`); defaults to the base tree's
    /// `[analysis] default_variant`.
    pub variant: Option<Variant>,
    /// Analysis profile narrowing the base `--with-dataflow` set
    /// (`--profile`, only valid with `--base`).
    pub profile: Option<AnalysisProfile>,
    /// Extra concept definition paths for the base `analyze` run
    /// (`--definitions`, only valid with `--base`).
    pub definitions: Vec<std::path::PathBuf>,
    /// Maximum findings returned by the plain list mode
    /// (`--limit`); offset-paginated like `strata search`/`reach`.
    pub limit: Option<usize>,
    /// Offset into the sorted finding list (`--cursor`, default 0);
    /// only valid with `--limit`-style list pagination.
    pub cursor: Option<usize>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Resolve the requested fact-type filter to known finding types.
fn validated_types(opts: &FindingsOptions) -> Result<Vec<&str>, String> {
    if opts.types.is_empty() {
        return Ok(FINDING_FACT_TYPES.to_vec());
    }
    opts.types
        .iter()
        .map(|t| {
            if FINDING_FACT_TYPES.contains(&t.as_str()) {
                Ok(t.as_str())
            } else {
                Err(format!(
                    "error: {t} is not a finding fact type (expected one of: {})",
                    FINDING_FACT_TYPES.join(", ")
                ))
            }
        })
        .collect()
}

/// Collect `(fact_type, Fact)` pairs for every finding-type fact in
/// the store, honoring the type/function filters.
fn fact_pairs(
    store: &FactStore,
    opts: &FindingsOptions,
) -> Result<Vec<(String, strata_core::fact_store::Fact)>, String> {
    let types = validated_types(opts)?;
    let mut pairs = Vec::new();
    for t in types {
        // The `function` filter is pushed into SQL on the normalized
        // function column — equivalent to the post-filter on
        // `finding_key`'s function (same payload field), but avoids
        // deserializing discarded rows.
        for fact in store
            .query_by_type_and_function(t, opts.function.as_deref())
            .map_err(|e| e.to_string())?
        {
            if finding_key(&fact, t).is_some() {
                pairs.push((t.to_string(), fact));
            }
        }
    }
    Ok(pairs)
}

/// Collect `(finding key, source path)` pairs for every
/// finding-type fact in the store, honoring the type/function
/// filters. The path is the fact's provenance `source` — the
/// `[[suppress]] path` glob matches against it (X28).
fn collect(store: &FactStore, opts: &FindingsOptions) -> Result<Vec<(FindingKey, String)>, String> {
    let mut pairs: Vec<(FindingKey, String)> = fact_pairs(store, opts)?
        .iter()
        .filter_map(|(t, f)| finding_key(f, t).map(|k| (k, f.provenance().source.clone())))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(pairs)
}

/// `[[suppress]]` rules plus the config root they were discovered
/// under (X28 — `docs/decisions/finding-suppressions.md`).
/// Suppression is a view-layer filter: it partitions keys out of
/// list output and gate computations but never touches the store,
/// and `--record` keeps the raw set so baselines stay
/// suppression-agnostic.
fn suppressions_for(db_path: &str) -> (Vec<Suppression>, std::path::PathBuf) {
    discover_config(Path::new(db_path))
        .map(|c| (c.suppress.clone(), c.root.clone()))
        .unwrap_or_default()
}

/// The entity text a suppression rule's `entity` substring matches:
/// the finding's function, subject, and qualifier.
fn entity_text(k: &FindingKey) -> String {
    format!("{} {} {}", k.function, k.subject, k.qualifier)
}

/// The path a suppression rule's `path` glob matches: the fact's
/// recorded source, relativized to the config root when it is
/// absolute and beneath it.
fn match_path(source: &str, root: &Path) -> String {
    let p = Path::new(source);
    if p.is_absolute() {
        if let Ok(rel) = p.strip_prefix(root) {
            return rel.display().to_string();
        }
    }
    source.to_string()
}

/// Partition `pairs` into `(active keys, suppressed count)` under
/// `rules`. `root` is the config root used to relativize absolute
/// source paths before glob matching.
fn partition_keys(
    pairs: &[(FindingKey, String)],
    rules: &[Suppression],
    root: &Path,
) -> (Vec<FindingKey>, usize) {
    if rules.is_empty() {
        return (pairs.iter().map(|(k, _)| k.clone()).collect(), 0);
    }
    let today = strata_core::suppress::today();
    let (active, suppressed) = partition_suppressed(pairs, rules, today, |(k, src)| MatchFields {
        rule: k.fact_type.clone(),
        diag_kind: None,
        entity_text: entity_text(k),
        path: Some(match_path(src, root)),
    });
    (
        active.into_iter().map(|(k, _)| k.clone()).collect(),
        suppressed.len(),
    )
}

fn key_line(k: &FindingKey) -> String {
    let mut s = format!("{} {} {}", k.fact_type, k.function, k.subject);
    if !k.qualifier.is_empty() {
        s.push_str(&format!(" ({})", k.qualifier));
    }
    s
}

/// Run `strata findings` against the fact store at `db_path`.
pub fn run(db_path: &str, opts: &FindingsOptions, out: &mut dyn Write) -> ExitCode {
    if opts.record.is_some() && opts.baseline.is_some() {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --record and --baseline are mutually exclusive",
        );
    }
    if opts.sarif && (opts.record.is_some() || opts.baseline.is_some() || opts.compare.is_some()) {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --sarif cannot be combined with --record, --baseline, or --compare",
        );
    }
    if opts.variant_diff
        && (opts.record.is_some()
            || opts.baseline.is_some()
            || opts.compare.is_some()
            || opts.sarif)
    {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --variant-diff cannot be combined with --record, --baseline, --compare, or --sarif",
        );
    }
    if opts.compare.is_some() && (opts.record.is_some() || opts.baseline.is_some()) {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --compare cannot be combined with --record or --baseline",
        );
    }
    if opts.base.is_some()
        && (opts.record.is_some()
            || opts.baseline.is_some()
            || opts.compare.is_some()
            || opts.sarif
            || opts.variant_diff)
    {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --base cannot be combined with --record, --baseline, --compare, --sarif, or --variant-diff",
        );
    }
    if (opts.with_dataflow || opts.with_callgraph) && opts.base.is_none() {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --with-dataflow/--with-callgraph require --base",
        );
    }
    if (opts.variant.is_some() || opts.profile.is_some() || !opts.definitions.is_empty())
        && opts.base.is_none()
    {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --variant/--profile/--definitions require --base",
        );
    }
    if (opts.limit.is_some() || opts.cursor.is_some())
        && (opts.record.is_some()
            || opts.baseline.is_some()
            || opts.compare.is_some()
            || opts.sarif
            || opts.variant_diff
            || opts.base.is_some())
    {
        return cli_error(
            opts.json,
            "usage",
            ErrorClass::Usage,
            "error: --limit/--cursor apply only to the plain findings list",
        );
    }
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
    if opts.sarif {
        // SARIF export covers finding facts plus stored diagnostics
        // (parse errors etc.) — the full "results" surface SARIF
        // consumers like code-scanning UIs expect (X4 first slice).
        let mut pairs = match fact_pairs(&store, opts) {
            Ok(p) => p,
            Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
        };
        match store.query_by_type("diagnostic") {
            Ok(facts) => {
                for fact in facts {
                    pairs.push(("diagnostic".to_string(), fact));
                }
            }
            Err(e) => {
                return cli_error(
                    opts.json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error querying diagnostics: {e}"),
                );
            }
        }
        let doc = strata_core::sarif::sarif_log(
            pairs.iter().map(|(t, f)| (t.as_str(), f)),
            env!("CARGO_PKG_VERSION"),
        );
        match serde_json::to_string_pretty(&doc) {
            Ok(text) => {
                let _ = writeln!(out, "{text}");
                ExitCode::SUCCESS
            }
            Err(e) => cli_error(
                opts.json,
                "sarif_error",
                ErrorClass::Internal,
                format!("error serializing SARIF log: {e}"),
            ),
        }
    } else if opts.variant_diff {
        run_variant_diff(&store, db_path, opts, out)
    } else {
        let pairs = match collect(&store, opts) {
            Ok(k) => k,
            Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
        };
        if let Some(other_path) = &opts.compare {
            return run_compare(other_path, opts, &pairs, db_path, out);
        }
        if let Some(base_ref) = &opts.base {
            return run_base(base_ref, opts, &pairs, db_path, out);
        }
        run_text_modes(db_path, opts, &pairs, out)
    }
}

/// `--variant-diff` mode (X6 first slice): group finding keys by the
/// canonical variant each fact was stored under and report
/// configuration-conditional findings — present under some variants,
/// absent under others.
fn run_variant_diff(
    store: &FactStore,
    db_path: &str,
    opts: &FindingsOptions,
    out: &mut dyn Write,
) -> ExitCode {
    let agnostic = Variant::agnostic().to_canonical_string();
    let types = match validated_types(opts) {
        Ok(t) => t,
        Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
    };
    // (finding key, canonical variant) per finding fact instance.
    let mut pairs: Vec<(FindingKey, String)> = Vec::new();
    for t in types {
        let facts =
            match store.query_by_type_with_variants_and_function(t, opts.function.as_deref()) {
                Ok(f) => f,
                Err(e) => {
                    return cli_error(
                        opts.json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error querying {t} facts: {e}"),
                    );
                }
            };
        for (fact, variant) in facts {
            if let Some(k) = finding_key(&fact, t) {
                pairs.push((k, variant.unwrap_or_else(|| agnostic.clone())));
            }
        }
    }
    let diff: VariantDiff = variant_diff(pairs.iter().map(|(k, v)| (k.clone(), v.as_str())));
    let request = serde_json::json!({
        "db": db_path,
        "types": opts.types,
        "function": opts.function,
        "variant_diff": true,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({
                "variants": diff.variants,
                "shared": diff.shared,
                "conditional": diff.conditional,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} finding(s) across {} variant(s) in {db_path}:",
            diff.shared.len() + diff.conditional.len(),
            diff.variants.len()
        );
        for v in &diff.variants {
            let n = pairs.iter().filter(|(_, pv)| pv == v).count();
            let _ = writeln!(out, "  variant {v}: {n} finding instance(s)");
        }
        let _ = writeln!(
            out,
            "{} shared, {} variant-conditional finding(s):",
            diff.shared.len(),
            diff.conditional.len()
        );
        for c in &diff.conditional {
            let _ = writeln!(
                out,
                "  {} — present under [{}], absent under [{}]",
                key_line(&c.key),
                c.present_under.join(", "),
                c.absent_under.join(", ")
            );
        }
    }
    ExitCode::SUCCESS
}

/// `--compare <db>` mode: diff this store's findings against a second
/// live store's findings (same type/function filters applied to both).
/// `new` = present here but not there; `resolved` = the reverse.
/// Exits `FAILURE` when new findings appear, matching `--baseline`.
fn run_compare(
    other_path: &str,
    opts: &FindingsOptions,
    pairs: &[(FindingKey, String)],
    db_path: &str,
    out: &mut dyn Write,
) -> ExitCode {
    let other = match FactStore::open(Path::new(other_path)) {
        Ok(s) => s,
        Err(e) => {
            return cli_error(
                opts.json,
                "store_error",
                ErrorClass::Internal,
                format!("error opening fact store {other_path}: {e}"),
            );
        }
    };
    let other_pairs = match collect(&other, opts) {
        Ok(k) => k,
        Err(e) => return cli_error(opts.json, "usage", ErrorClass::Usage, e),
    };
    // X28: each side's findings are filtered by its own store's
    // `[[suppress]]` rules before diffing.
    let (rules, root) = suppressions_for(db_path);
    let (keys, suppressed) = partition_keys(pairs, &rules, &root);
    let (other_rules, other_root) = suppressions_for(other_path);
    let (other_keys, other_suppressed) = partition_keys(&other_pairs, &other_rules, &other_root);
    let diff = diff_findings(&keys, &other_keys);
    let request = serde_json::json!({
        "compare": other_path,
        "types": opts.types,
        "function": opts.function,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({
                "compare": other_path,
                "new": diff.new,
                "resolved": diff.resolved,
                "unchanged": diff.unchanged,
                "suppressed": suppressed,
                "other_suppressed": other_suppressed,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} new, {} resolved, {} unchanged (vs {other_path}){}",
            diff.new.len(),
            diff.resolved.len(),
            diff.unchanged,
            suppressed_suffix(suppressed + other_suppressed)
        );
        if !diff.new.is_empty() {
            let _ = writeln!(out, "new findings:");
            for k in &diff.new {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
        if !diff.resolved.is_empty() {
            let _ = writeln!(out, "resolved findings:");
            for k in &diff.resolved {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
    }
    if diff.new.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// ` (N suppressed)` suffix for text summaries, empty when zero.
fn suppressed_suffix(n: usize) -> String {
    if n == 0 {
        String::new()
    } else {
        format!(" ({n} suppressed)")
    }
}

/// Run `git <args>` in the current directory; returns trimmed stdout.
fn git(args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// `--base <git-ref>` mode (X34 first slice): resolve the ref, check
/// out a temporary detached worktree, run `analyze` into a scratch
/// store (forwarding `--with-dataflow`/`--with-callgraph`), collect
/// its findings under the same filters, and diff. `new` = findings
/// the change introduces; exits `FAILURE` on any, matching
/// `--baseline`/`--compare`.
fn run_base(
    base_ref: &str,
    opts: &FindingsOptions,
    pairs: &[(FindingKey, String)],
    db_path: &str,
    out: &mut dyn Write,
) -> ExitCode {
    let sha = match git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{base_ref}^{{commit}}"),
    ]) {
        Ok(s) if !s.is_empty() => s,
        Ok(_) => {
            return cli_error(
                opts.json,
                "base_error",
                ErrorClass::Usage,
                format!(
                    "error: `{base_ref}` does not resolve to a commit (run from a git worktree)"
                ),
            );
        }
        Err(e) => {
            return cli_error(
                opts.json,
                "base_error",
                ErrorClass::Internal,
                format!("error resolving git ref {base_ref}: {e}"),
            );
        }
    };

    // Scratch dir: worktree + scratch fact store, removed on all
    // exits below.
    let tmp = std::env::temp_dir().join(format!(
        "strata-findings-base-{}-{}",
        std::process::id(),
        &sha[..sha.len().min(12)]
    ));
    let _ = fs::remove_dir_all(&tmp);
    if let Err(e) = fs::create_dir_all(&tmp) {
        return cli_error(
            opts.json,
            "base_error",
            ErrorClass::Internal,
            format!("error creating scratch dir {}: {e}", tmp.display()),
        );
    }
    let worktree = tmp.join("wt");
    let wt_s = worktree.to_string_lossy().to_string();
    let base_db = tmp.join("facts.db");
    let base_db_s = base_db.to_string_lossy().to_string();

    let result = (|| -> Result<(Vec<FindingKey>, String), String> {
        git(&["worktree", "add", "--detach", &wt_s, &sha])?;
        let store = FactStore::open(&base_db).map_err(|e| e.to_string())?;
        let cfg = discover_config(&worktree);
        // Mirror `strata analyze` variant selection: explicit
        // `--variant` wins, else the base tree's
        // `[analysis] default_variant`, else agnostic.
        let variant = opts.variant.clone().unwrap_or_else(|| {
            cfg.as_ref()
                .and_then(|c| c.analysis_default_variant.clone())
                .unwrap_or_default()
        });
        analyze::run(
            &worktree,
            &store,
            &analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &opts.definitions,
                config: cfg.as_ref(),
                with_callgraph: opts.with_callgraph,
                with_dataflow: opts.with_dataflow,
                dataflow_db: Some(base_db_s.as_str()),
                cache_dir: None,
                profile: opts.profile,
            },
        )
        .map_err(|e| format!("analyze at {base_ref} ({sha}): {e}"))?;
        // X28: the base store's findings are filtered by the base
        // tree's own `[[suppress]]` rules (the config `analyze` just
        // used), mirroring the current side.
        let base_rules = cfg.as_ref().map(|c| c.suppress.clone()).unwrap_or_default();
        let base_root = cfg.as_ref().map(|c| c.root.clone()).unwrap_or_default();
        let (base_keys, _) = partition_keys(&collect(&store, opts)?, &base_rules, &base_root);
        Ok((base_keys, variant.to_canonical_string()))
    })();

    // Always detach the worktree and drop the scratch dir.
    let _ = git(&["worktree", "remove", "--force", &wt_s]);
    let _ = fs::remove_dir_all(&tmp);

    let (base_keys, base_variant) = match result {
        Ok(k) => k,
        Err(e) => {
            return cli_error(opts.json, "base_error", ErrorClass::Internal, e);
        }
    };
    let (rules, root) = suppressions_for(db_path);
    let (keys, suppressed) = partition_keys(pairs, &rules, &root);
    let diff = diff_findings(&keys, &base_keys);
    let label = format!("{base_ref} ({})", &sha[..sha.len().min(12)]);
    let request = serde_json::json!({
        "base": base_ref,
        "resolved": sha,
        "types": opts.types,
        "function": opts.function,
        "with_dataflow": opts.with_dataflow,
        "with_callgraph": opts.with_callgraph,
        "variant": base_variant,
        "profile": opts.profile.map(|p| p.name()),
        "definitions": opts
            .definitions
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>(),
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({
                "base": label,
                "new": diff.new,
                "resolved": diff.resolved,
                "unchanged": diff.unchanged,
                "suppressed": suppressed,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} new, {} resolved, {} unchanged (vs base {label}){}",
            diff.new.len(),
            diff.resolved.len(),
            diff.unchanged,
            suppressed_suffix(suppressed)
        );
        if !diff.new.is_empty() {
            let _ = writeln!(out, "new findings:");
            for k in &diff.new {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
        if !diff.resolved.is_empty() {
            let _ = writeln!(out, "resolved findings:");
            for k in &diff.resolved {
                let _ = writeln!(out, "  {}", key_line(k));
            }
        }
    }
    if diff.new.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn run_text_modes(
    db_path: &str,
    opts: &FindingsOptions,
    pairs: &[(FindingKey, String)],
    out: &mut dyn Write,
) -> ExitCode {
    let request = serde_json::json!({
        "db": db_path,
        "types": opts.types,
        "function": opts.function,
        "record": opts.record,
        "baseline": opts.baseline,
    });

    if let Some(path) = &opts.record {
        let baseline = FindingBaseline::record(pairs.iter().map(|(k, _)| k.clone()).collect());
        let text = match baseline.to_json() {
            Ok(t) => t,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error serializing baseline: {e}"),
                );
            }
        };
        if let Err(e) = fs::write(path, format!("{text}\n")) {
            return cli_error(
                opts.json,
                "baseline_error",
                ErrorClass::Internal,
                format!("error writing baseline {path}: {e}"),
            );
        }
        if opts.json {
            let env = ResultEnvelope::new(
                "findings",
                request,
                serde_json::json!({"recorded": path, "count": baseline.findings.len()}),
            );
            let _ = writeln!(out, "{}", env.to_json_string_pretty());
        } else {
            let _ = writeln!(
                out,
                "recorded {} finding(s) to {path}",
                baseline.findings.len()
            );
        }
        return ExitCode::SUCCESS;
    }

    if let Some(path) = &opts.baseline {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error reading baseline {path}: {e}"),
                );
            }
        };
        let baseline = match FindingBaseline::parse(&text) {
            Ok(b) => b,
            Err(e) => {
                return cli_error(
                    opts.json,
                    "baseline_error",
                    ErrorClass::Internal,
                    format!("error in baseline {path}: {e}"),
                );
            }
        };
        // X28: suppressed findings are excluded from the "new
        // findings" gate; `--record` above keeps the raw set.
        let (rules, root) = suppressions_for(db_path);
        let (keys, suppressed) = partition_keys(pairs, &rules, &root);
        let diff = baseline.diff(&keys);
        if opts.json {
            let env = ResultEnvelope::new(
                "findings",
                request,
                serde_json::json!({
                    "baseline": path,
                    "new": diff.new,
                    "resolved": diff.resolved,
                    "unchanged": diff.unchanged,
                    "suppressed": suppressed,
                }),
            );
            let _ = writeln!(out, "{}", env.to_json_string_pretty());
        } else {
            let _ = writeln!(
                out,
                "{} new, {} resolved, {} unchanged (baseline: {path}){}",
                diff.new.len(),
                diff.resolved.len(),
                diff.unchanged,
                suppressed_suffix(suppressed)
            );
            if !diff.new.is_empty() {
                let _ = writeln!(out, "new findings:");
                for k in &diff.new {
                    let _ = writeln!(out, "  {}", key_line(k));
                }
            }
            if !diff.resolved.is_empty() {
                let _ = writeln!(out, "resolved findings:");
                for k in &diff.resolved {
                    let _ = writeln!(out, "  {}", key_line(k));
                }
            }
        }
        // CI gate: any finding not covered by the baseline fails.
        return if diff.new.is_empty() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    // X28: list output shows only unsuppressed findings; the count
    // stays visible so triage doesn't silently lose coverage.
    let (rules, root) = suppressions_for(db_path);
    let (keys, suppressed) = partition_keys(pairs, &rules, &root);
    // Offset pagination (`--limit`/`--cursor`): `keys` is sorted, so a
    // plain slice is a stable page; the next cursor is the offset
    // just past the returned page when more findings remain.
    let total = keys.len();
    let start = opts.cursor.unwrap_or(0).min(total);
    let page: Vec<FindingKey> = match opts.limit {
        Some(limit) => keys[start..].iter().take(limit).cloned().collect(),
        None => keys[start..].to_vec(),
    };
    let truncated = start + page.len() < total;
    let next_cursor = if truncated {
        Some((start + page.len()).to_string())
    } else {
        None
    };
    let returned = page.len();
    if opts.json {
        let env = ResultEnvelope::new(
            "findings",
            request,
            serde_json::json!({
                "db": db_path,
                "count": total,
                "returned": returned,
                "suppressed": suppressed,
                "findings": page,
            }),
        )
        .page(PageInfo {
            limit: opts.limit,
            returned,
            truncated,
            cursor: next_cursor,
        });
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "{} finding(s) in {db_path}{}{}:",
            total,
            suppressed_suffix(suppressed),
            if opts.limit.is_some() || opts.cursor.is_some() {
                format!(" (showing {}–{})", start + 1, start + page.len())
            } else {
                String::new()
            }
        );
        for k in &page {
            let _ = writeln!(out, "  {}", key_line(k));
        }
        if truncated {
            let _ = writeln!(
                out,
                "  ... {} more (use --cursor {})",
                total - start - page.len(),
                start + page.len()
            );
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::fact_store::{Fact, Provenance};

    fn dead_store(function: &str, variable: &str) -> Fact {
        Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: function.into(),
            variable: variable.into(),
            row: 1,
            col: 1,
            provenance: Provenance::default(),
        }
    }

    fn temp_store(tag: &str) -> (std::path::PathBuf, FactStore) {
        let dir =
            std::env::temp_dir().join(format!("strata-findings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let store = FactStore::open(&dir.join("facts.db")).unwrap();
        (dir, store)
    }

    #[test]
    fn lists_and_filters_findings() {
        let (_dir, store) = temp_store("list");
        store.insert(&dead_store("f", "x")).unwrap();
        store.insert(&dead_store("g", "y")).unwrap();
        store
            .insert(&Fact::File {
                path: "a.rs".into(),
                language: "rust".into(),
                provenance: Provenance::default(),
            })
            .unwrap();

        let keys = collect(&store, &FindingsOptions::default()).unwrap();
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|(k, _)| k.fact_type == "dead_store"));

        let keys = collect(
            &store,
            &FindingsOptions {
                types: vec!["dead_store".into()],
                function: Some("f".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].0.function, "f");

        let opts = FindingsOptions {
            types: vec!["file".into()],
            ..Default::default()
        };
        assert!(collect(&store, &opts).is_err());

        let _ = fs::remove_dir_all(&_dir);
    }

    #[test]
    fn list_paginates_with_limit_and_cursor() {
        let (dir, store) = temp_store("page");
        for v in ["a", "b", "c"] {
            store.insert(&dead_store("f", v)).unwrap();
        }
        drop(store);
        let db = dir.join("facts.db").to_string_lossy().to_string();

        // Page 1: limit 2 of 3 sorted findings.
        let mut out = Vec::new();
        let code = run(
            &db,
            &FindingsOptions {
                limit: Some(2),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        let results = &doc["results"];
        assert_eq!(results["count"], 3);
        assert_eq!(results["returned"], 2);
        assert_eq!(results["findings"].as_array().unwrap().len(), 2);
        assert_eq!(doc["page"]["truncated"], true);
        assert_eq!(doc["page"]["cursor"], "2");

        // Page 2: cursor 2 returns the remainder, untruncated.
        let mut out = Vec::new();
        let code = run(
            &db,
            &FindingsOptions {
                limit: Some(2),
                cursor: Some(2),
                json: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["results"]["returned"], 1);
        assert_eq!(doc["page"]["truncated"], false);
        assert!(doc["page"]["cursor"].is_null());

        // Pagination flags are rejected on non-list modes.
        let mut out = Vec::new();
        let code = run(
            &db,
            &FindingsOptions {
                limit: Some(2),
                record: Some(dir.join("b.json").to_string_lossy().to_string()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_then_baseline_gate() {
        let dir = std::env::temp_dir().join(format!("strata-findings-cli-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("facts.db");
        let store = FactStore::open(&db).unwrap();
        store.insert(&dead_store("f", "x")).unwrap();
        drop(store);

        let db_s = db.to_string_lossy().to_string();
        let baseline = dir.join("baseline.json").to_string_lossy().to_string();

        // Record, then compare: no new findings -> SUCCESS.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                record: Some(baseline.clone()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let code = run(
            &db_s,
            &FindingsOptions {
                baseline: Some(baseline.clone()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        // A new finding -> FAILURE.
        let store = FactStore::open(&db).unwrap();
        store.insert(&dead_store("f", "y")).unwrap();
        drop(store);
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                baseline: Some(baseline),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 new"), "{text}");
        assert!(text.contains("dead_store f y"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compare_mode_diffs_two_live_stores() {
        let dir = std::env::temp_dir().join(format!("strata-findings-cmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_a = dir.join("a.db");
        let db_b = dir.join("b.db");
        let store_a = FactStore::open(&db_a).unwrap();
        store_a.insert(&dead_store("f", "x")).unwrap();
        drop(store_a);
        let store_b = FactStore::open(&db_b).unwrap();
        store_b.insert(&dead_store("f", "y")).unwrap();
        drop(store_b);

        // a has {f:x}, b has {f:y}: from a's perspective f:x is
        // resolved and f:y is new -> FAILURE.
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 new"), "{text}");
        assert!(text.contains("dead_store f y"), "{text}");
        assert!(text.contains("dead_store f x"), "{text}"); // resolved list

        // Identical stores -> SUCCESS.
        let store_a = FactStore::open(&db_a).unwrap();
        store_a.insert(&dead_store("f", "y")).unwrap();
        drop(store_a);
        let store_b = FactStore::open(&db_b).unwrap();
        store_b.insert(&dead_store("f", "x")).unwrap();
        drop(store_b);
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);

        // --compare is mutually exclusive with --record/--baseline/--sarif.
        let mut out = Vec::new();
        let code = run(
            &db_a.to_string_lossy(),
            &FindingsOptions {
                compare: Some(db_b.to_string_lossy().to_string()),
                sarif: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn variant_diff_groups_findings_by_variant() {
        let dir =
            std::env::temp_dir().join(format!("strata-findings-vdiff-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("facts.db");
        let store = FactStore::open(&db).unwrap();
        let agnostic = strata_core::variant::Variant::agnostic();
        let linux = strata_core::variant::Variant::platform("linux");
        // `f:x` under both variants (shared); `g:y` only under linux.
        store
            .insert_with_variant(&dead_store("f", "x"), &agnostic)
            .unwrap();
        store
            .insert_with_variant(&dead_store("f", "x"), &linux)
            .unwrap();
        store
            .insert_with_variant(&dead_store("g", "y"), &linux)
            .unwrap();
        drop(store);

        let mut out = Vec::new();
        let code = run(
            &db.to_string_lossy(),
            &FindingsOptions {
                variant_diff: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("variant-conditional"), "{text}");
        assert!(text.contains("dead_store g y"), "{text}");
        assert!(text.contains("platform"), "{text}");

        // Mutually exclusive with --baseline.
        let mut out = Vec::new();
        let code = run(
            &db.to_string_lossy(),
            &FindingsOptions {
                variant_diff: true,
                baseline: Some("b.json".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sarif_mode_emits_log_document() {
        let (dir, store) = temp_store("sarif");
        store.insert(&dead_store("f", "x")).unwrap();
        drop(store);
        let db_s = dir.join("facts.db").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                sarif: true,
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let doc: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(doc["version"], "2.1.0");
        let results = doc["runs"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["ruleId"], "dead_store");
        // --sarif is mutually exclusive with baseline modes.
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                sarif: true,
                record: Some("x.json".into()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn suppress_rules_filter_list_but_record_stays_raw() {
        let dir = std::env::temp_dir().join(format!("strata-findings-sup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // `[[suppress]]` in the config nearest the store suppresses
        // `dead_store` findings whose entity text contains "f".
        fs::write(
            dir.join("strata.toml"),
            "[[suppress]]\nfinding = \"dead_store\"\nentity = \"f\"\n",
        )
        .unwrap();
        let db = dir.join("facts.db");
        let store = FactStore::open(&db).unwrap();
        store.insert(&dead_store("f", "x")).unwrap();
        store.insert(&dead_store("g", "y")).unwrap();
        drop(store);
        let db_s = db.to_string_lossy().to_string();

        // List shows only the unsuppressed finding and reports the
        // suppressed count.
        let mut out = Vec::new();
        let code = run(&db_s, &FindingsOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 finding(s)"), "{text}");
        assert!(text.contains("(1 suppressed)"), "{text}");
        assert!(text.contains("dead_store g y"), "{text}");
        assert!(!text.contains("dead_store f x"), "{text}");

        // --record keeps the raw set: baselines stay
        // suppression-agnostic.
        let baseline = dir.join("baseline.json").to_string_lossy().to_string();
        let mut out = Vec::new();
        let code = run(
            &db_s,
            &FindingsOptions {
                record: Some(baseline.clone()),
                ..Default::default()
            },
            &mut out,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let recorded =
            strata_core::findings::FindingBaseline::parse(&fs::read_to_string(&baseline).unwrap())
                .unwrap();
        assert_eq!(recorded.findings.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_scoped_suppress_rules_match_source() {
        let dir = std::env::temp_dir().join(format!("strata-findings-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("strata.toml"),
            "[[suppress]]\nfinding = \"dead_store\"\npath = \"legacy/**\"\n",
        )
        .unwrap();
        let db = dir.join("facts.db");
        let store = FactStore::open(&db).unwrap();
        let with_source = |function: &str, source: &str| Fact::DeadStore {
            analysis: "dead-stores".into(),
            function: function.into(),
            variable: "x".into(),
            row: 1,
            col: 1,
            provenance: Provenance {
                source: source.into(),
                ..Provenance::default()
            },
        };
        store.insert(&with_source("f", "legacy/old.rs")).unwrap();
        store.insert(&with_source("g", "src/new.rs")).unwrap();
        drop(store);
        let db_s = db.to_string_lossy().to_string();

        let mut out = Vec::new();
        let code = run(&db_s, &FindingsOptions::default(), &mut out);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("1 finding(s)"), "{text}");
        assert!(text.contains("(1 suppressed)"), "{text}");
        assert!(text.contains("dead_store g x"), "{text}");
        assert!(!text.contains("dead_store f x"), "{text}");

        let _ = fs::remove_dir_all(&dir);
    }
}
