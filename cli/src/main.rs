use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use strata_core::build::{
    cargo, cmake, cmake_presets, compile_commands, gradle, maven, meson, package_json,
};
use strata_core::cache::ContentCache;
use strata_core::dataflow::{
    available_definitions, available_expressions, available_variables, branch_pruning,
    constant_propagation, dead_stores, interval_analysis, liveness, reaching_definitions,
    taint_analysis, unreachable_blocks, unused_variables, use_def_chains,
};
use strata_core::error::{ErrorClass, ErrorEnvelope};
use strata_core::fact_store::{Certainty, DefSite, Fact, FactQuery, FactStore, Provenance};
use strata_core::result::{PageInfo, ResultEnvelope, ResultStatus, SnapshotInfo};
use strata_core::variant::Variant;
use strata_core::{build, config, deps, plugin, scan, versions};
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
use strata_frontends::model::{Symbol, SymbolKind};
use strata_frontends::python::cfg::{
    function_graphs as python_function_graphs, PYTHON_CFG_ASSUMPTIONS,
};
use strata_frontends::rust::cfg::{function_graphs_with_variants, CFG_ASSUMPTIONS};
use strata_frontends::ts::cfg::{
    function_graphs_with_variants as ts_graphs_with_variants, TS_CFG_ASSUMPTIONS,
};
use strata_frontends::{python::PythonFile, rust::RustFile, ts::TsFile};

use strata_cli::{
    analyze, calls, cli_error, concepts, corpus, diagnostics, diff, entities, facts, summaries,
};

fn usage() -> ! {
    eprintln!("usage: strata <command> [args]");
    eprintln!();
    eprintln!("commands:");
    eprintln!("  scan <path> [--json]        scan a repository and print a file inventory");
    eprintln!("  config <dir> [--json]        show the discovered strata.toml project config");
    eprintln!("  build <makefile> [--set K=V]... [--json]");
    eprintln!("                           parse a Makefile and print the build model");
    eprintln!("  cargo <manifest.toml> [--json]  parse a Cargo manifest and print the build model");
    eprintln!(
        "  cmake <CMakeLists.txt> [--json]  parse a CMakeLists.txt and print the build model"
    );
    eprintln!("  meson <meson.build> [--json]  parse a meson.build and print the build model");
    eprintln!("  maven <pom.xml> [--json]     parse a Maven pom.xml and print the build model");
    eprintln!("  gradle <build.gradle|build.gradle.kts> [--json]");
    eprintln!("                           parse a Gradle build script and print the build model");
    eprintln!("  package <package.json|dir> [--json] [--node <version>] [--run <script>]  parse an npm package.json and print the build model (--node sets the runtime version for versioned exports/imports conditions; --run prints the pre/script/post sequence)");
    eprintln!("  compile-commands <compile_commands.json|dir> [--json]");
    eprintln!("                           parse a compile_commands.json database and print the build model");
    eprintln!("  cmake-presets <CMakePresets.json|dir> [--json]");
    eprintln!("                           parse CMakePresets.json / CMakeUserPresets.json and print the preset model");
    eprintln!("  versions <dir> [--db <path>] [--variant JSON] [--json]");
    eprintln!("                           detect declared language/toolchain versions");
    eprintln!("  deps <dir> [--db <path>] [--variant JSON] [--json]");
    eprintln!(
        "                           detect dependency versions in lockfiles/requirements files"
    );
    eprintln!("  generated <makefile> [--json]  parse a Makefile and print generated artifacts");
    eprintln!("  symbols <file.rs|file.py|file.go|file.c|file.h|file.js|file.ts> [--json]  parse a source file and print its symbols");
    eprintln!(
        "  dataflow <file.rs|file.py|file.go|file.c|file.h|file.cpp|file.cc|file.cxx|file.hpp|file.hh|file.hxx|file.js|file.ts|file.java> [--db <path>] [--analysis reaching-definitions|liveness|dead-stores|use-def-chains|available-variables|available-definitions|available-expressions|constant-propagation|unused-variables|unreachable-blocks|branch-pruning|interval-analysis|taint-analysis] [--variant JSON] [--cache <dir>] [--json]"
    );
    eprintln!(
        "                           run a data-flow analysis on a Rust, Python, Go, C, or JavaScript file"
    );
    eprintln!("  calls <crate-root.rs|script.py|file.go|file.c|file.h|file.cpp|file.cc|file.cxx|file.hpp|file.hh|file.hxx|file.js|file.ts|file.java> [--db <path>] [--callers-of NAME] [--variant JSON] [--json]");
    eprintln!("                           build the call graph and print call edges");
    eprintln!("  callers <facts.db> <entity> [--limit N] [--cursor ID] [--json]   print stored callers of an entity (canonical id or ::suffix)");
    eprintln!("  callees <facts.db> <entity> [--limit N] [--cursor ID] [--json]   print stored callees of an entity (canonical id or ::suffix)");
    eprintln!("  reach <facts.db> <entity> [--callees] [--depth N] [--limit N] [--json]");
    eprintln!("                           bounded transitive call-graph reachability (2E/E5)");
    eprintln!("  concepts <dir> [--db <path>] [--variant JSON] [--definitions <path>]... [--export <file.json>] [--json]");
    eprintln!("                           classify repository entities against built-in and file-defined concepts");
    eprintln!("  concepts suites <dir|file.toml> [--definitions <path>]... [--json]");
    eprintln!(
        "                           run per-concept test suites (2F/F3); nonzero exit on failures"
    );
    eprintln!("  confirm <facts.db> <entity> <concept> --verdict V [--note TEXT] [--json]");
    eprintln!("                           record a human concept verdict override (2F/F5)");
    eprintln!("  overrides <facts.db> [--json]  list stored concept overrides");
    eprintln!("  entities <dir> [--db <path>] [--cache <dir>] [--variant JSON] [--json]");
    eprintln!("                           extract canonical semantic entities (files, symbols, imports) as facts");
    eprintln!("                           (--export writes profiles+classifications as strata-entities/1 JSON)");
    eprintln!("  query <dir> [--concept NAME] [--verdict V] [--kind K] [--show-source] [--json] [--definitions <path>]...");
    eprintln!("                           navigate from a concept classification to source code");
    eprintln!("  diff <dir-a> <dir-b> [--json] [--definitions <path>]...   semantic diff between two project revisions");
    eprintln!("  export <facts.db>       print all stored facts as JSON");
    eprintln!("  import <facts.db> <file.json>");
    eprintln!("                           import facts exported by `strata export`");
    eprintln!("  corpus <manifest.toml> [--json] [--strict]");
    eprintln!("  corpus run <manifest.toml> [--checkout-dir DIR] [--only NAME]... [--with-callgraph] [--with-dataflow] [--baselines DIR] [--json]");
    eprintln!("                           validate/list a corpus manifest, or `run` it for baseline metrics (2H)");
    eprintln!("  search <facts.db> <query> [--limit N] [--json]");
    eprintln!("                           full-text search over stored facts (FTS5)");
    eprintln!(
        "  facts <facts.db> [--type T] [--producer P] [--function F] [--name N] [--concept C]"
    );
    eprintln!(
        "        [--module M] [--ecosystem E] [--diag-kind K] [--source PREFIX] [--variant JSON] [--limit N] [--cursor ID] [--json]"
    );
    eprintln!("                           structured fact query over stored facts (2E); --cursor continues a --limit page");
    eprintln!(
        "  diagnostics <facts.db> [--kind K] [--producer P] [--source PREFIX] [--variant JSON] [--limit N] [--cursor ID] [--json]"
    );
    eprintln!("                           read diagnostic facts as a strata-diagnostics/1 payload (2G/G2)");
    eprintln!("  plugin list <dir> [--json]  list discovered plugins (plugin.toml manifests)");
    eprintln!(
        "  plugin run <dir> <command> [--input <file.json>] [--timeout <secs>] [--db <facts.db>]"
    );
    eprintln!(
        "                           invoke a plugin over the protocol-v1 JSON stdio protocol; --db stores strata-facts/1 output with plugin provenance"
    );
    eprintln!();
    eprintln!("  --variant JSON         tag stored facts with a canonical variant");
    eprintln!("                           (e.g. '{{\"platform\":\"linux\"}}')");
    eprintln!(
        "  --json output           is wrapped in a strata-result/1 envelope
  --format json|text      output format; json is an alias for --json (text is default)"
    );
    eprintln!(
        "  analyze <dir> [--db <facts.db>] [--variant JSON] [--definitions <path>]... [--json]"
    );
    eprintln!("                           run the repository-level analysis suite (entities, concepts, versions, deps) into a fact store (default <dir>/.strata/facts.db)");
    eprintln!("  passes [--json]         list registered analysis passes and their metadata contract (2D/D1)");
    eprintln!("  summaries <lib.rs|main.rs> [--json]");
    eprintln!("                           compute interprocedural parameter/return constant summaries (2D/D4; Rust only)");
    eprintln!("  version                  print the version");
    std::process::exit(2);
}

/// Parse a `--variant` argument: canonical variant JSON.
fn parse_variant_arg(value: Option<String>) -> Result<Variant, ()> {
    value
        .as_deref()
        .and_then(Variant::from_canonical_string)
        .ok_or(())
}

fn variant_arg_error(json: bool) -> ExitCode {
    cli_error(
        json,
        "usage",
        ErrorClass::Usage,
        "error: --variant expects canonical variant JSON, e.g. '{\"platform\":\"linux\"}'",
    )
}

/// Print a parsed build model wrapped in a `strata-result/1` envelope
/// (`--json` on the build-model commands).
fn print_model_json<T: serde::Serialize>(
    command: &str,
    request: serde_json::Value,
    root: &str,
    model: &T,
) -> ExitCode {
    let payload = match serde_json::to_value(model) {
        Ok(v) => v,
        Err(e) => {
            eprintln!(
                "{}",
                ErrorEnvelope::new(
                    "serialization_failed",
                    ErrorClass::Internal,
                    format!("error serializing model: {e}"),
                )
                .to_json_string()
            );
            return ExitCode::FAILURE;
        }
    };
    let env =
        ResultEnvelope::new(command, request, payload).snapshot(SnapshotInfo::for_path(root, None));
    println!("{}", env.to_json_string_pretty());
    ExitCode::SUCCESS
}

/// Variant from the nearest `strata.toml` `[analysis] default_variant`,
/// used when `--variant` is not passed. `path` may be a file or directory;
/// discovery problems fall back to the agnostic variant.
fn configured_variant(path: &Path) -> Variant {
    match config::ProjectConfig::discover(path) {
        Ok(Some(c)) => c.analysis_default_variant.unwrap_or_default(),
        _ => Variant::agnostic(),
    }
}

/// Discover the project config for `path`, printing its warnings. Returns
/// `None` (with a warning) when the config is unreadable or invalid —
/// callers then proceed unfiltered rather than failing.
fn discover_config(path: &Path) -> Option<config::ProjectConfig> {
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
fn engine_disabled(cfg: &Option<config::ProjectConfig>, engine: &str) -> bool {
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
/// otherwise print warnings twice).
fn engine_disabled_quiet(path: &Path, engine: &str) -> bool {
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

/// `strata concepts suites <dir|file.toml>`: run per-concept test
/// suites (roadmap 2F/F3) against the builtin catalog plus
/// `--definitions` files and the suite directory's `concepts/`
/// subdirectory. Exits nonzero when any suite fails or names an
/// unknown concept; `--json` wraps the reports in a
/// `strata-result/1` envelope.
fn concept_suites_command(mut args: impl Iterator<Item = String>) -> ExitCode {
    let Some(path) = args.next() else {
        usage();
    };
    let mut json = false;
    let mut definition_paths: Vec<PathBuf> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--definitions" => match args.next() {
                Some(p) => definition_paths.push(PathBuf::from(p)),
                None => usage(),
            },
            "--json" => json = true,
            _ => usage(),
        }
    }
    let cfg = discover_config(Path::new(&path));
    if let Some(cfg) = &cfg {
        definition_paths.extend(cfg.concept_definition_paths());
    }
    let reports = match concepts::run_suites(Path::new(&path), &definition_paths) {
        Ok(r) => r,
        Err(e) => {
            return cli_error(
                json,
                "analysis_failed",
                ErrorClass::AnalysisFailed,
                format!("error running concept suites for {path}: {e}"),
            );
        }
    };
    if engine_disabled(&cfg, "concepts") {
        return ExitCode::SUCCESS;
    }
    if json {
        let env = ResultEnvelope::new(
            "concepts.suites",
            serde_json::json!({ "path": path }),
            serde_json::to_value(&reports).unwrap_or_default(),
        )
        .snapshot(SnapshotInfo::for_path_with_config(
            &path,
            None,
            cfg.as_ref(),
        ));
        println!("{}", env.to_json_string_pretty());
    } else {
        for r in &reports {
            match &r.results {
                None => println!(
                    "{}: FAIL (no definition named \"{}\")",
                    r.concept, r.concept
                ),
                Some(rs) => {
                    println!(
                        "{}: {} ({}/{} cases)",
                        r.concept,
                        if r.passed() { "PASS" } else { "FAIL" },
                        rs.len() - r.failed(),
                        rs.len()
                    );
                    for c in rs.iter().filter(|c| !c.passed) {
                        println!(
                            "  FAIL \"{}\": expected {:?}, got {}",
                            c.case,
                            c.expected,
                            c.actual
                                .map(|v| format!("{v:?}").to_lowercase())
                                .unwrap_or_else(|| "unclassified".to_string())
                        );
                    }
                }
            }
        }
    }
    if reports.iter().all(|r| r.passed()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn source_desc(source: &cargo::DepSource) -> String {
    match source {
        cargo::DepSource::Registry(v) => format!("v{v}"),
        cargo::DepSource::Path(p) => format!("path {p}"),
        cargo::DepSource::Git { url, detail } => {
            if detail.is_empty() {
                format!("git {url}")
            } else {
                format!("git {url} ({detail})")
            }
        }
        cargo::DepSource::Workspace => "workspace".to_string(),
    }
}

fn print_symbol(sym: &Symbol) {
    let kind = match sym.kind {
        SymbolKind::Function => "fn",
        SymbolKind::Struct => "struct",
        SymbolKind::Enum => "enum",
        SymbolKind::Union => "union",
        SymbolKind::Trait => "trait",
        SymbolKind::Impl => "impl",
        SymbolKind::Module => "mod",
        SymbolKind::Class => "class",
        SymbolKind::Use => "use",
        SymbolKind::Const => "const",
        SymbolKind::Static => "static",
        SymbolKind::TypeAlias => "type",
        SymbolKind::Macro => "macro",
        SymbolKind::Variable => "var",
    };
    let sig = if sym.signature.is_empty() {
        String::new()
    } else {
        format!("  {}", sym.signature)
    };
    println!(
        "  {:<7} {:<24} {}:{}-{}:{}{}",
        kind,
        sym.qualified_name(),
        sym.range.start_row + 1,
        sym.range.start_col,
        sym.range.end_row + 1,
        sym.range.end_col,
        sig
    );
}

/// Rewrite `--format json|text` (and `--format=json|text`) into the
/// `--json` flag or nothing, per the `--format` alias in
/// `docs/decisions/structured-query-results.md`. `text` is the default
/// and emits no flag. Invalid or missing values pass through untouched
/// so the command parser rejects them via `usage()`.
fn normalize_format_args(args: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        if arg == "--format" {
            match it.next().as_deref() {
                Some("json") => out.push("--json".to_string()),
                Some("text") => {}
                Some(v) => {
                    out.push("--format".to_string());
                    out.push(v.to_string());
                }
                None => out.push("--format".to_string()),
            }
        } else if let Some(v) = arg.strip_prefix("--format=") {
            match v {
                "json" => out.push("--json".to_string()),
                "text" => {}
                _ => out.push(arg),
            }
        } else {
            out.push(arg);
        }
    }
    out
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let command = args.next();
    let rest = normalize_format_args(args.collect());
    let mut args = rest.into_iter();
    match command.as_deref() {
        Some("scan") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if let Some(c) = &cfg {
                println!("config {}", c.path.display());
            }
            let opts = cfg.as_ref().map(|c| c.scan_options()).unwrap_or_default();
            match scan::scan_repository_opts(Path::new(&path), &opts) {
                Ok(repo) => {
                    for w in &repo.warnings {
                        eprintln!("warning: {w}");
                    }
                    if json {
                        let partial = !repo.warnings.is_empty();
                        let doc = serde_json::json!({
                            "root": repo.root,
                            "files": repo.files,
                            "warnings": repo.warnings,
                        });
                        let env =
                            ResultEnvelope::new("scan", serde_json::json!({"path": path}), doc)
                                .snapshot(SnapshotInfo::for_path_with_config(
                                    &path,
                                    None,
                                    cfg.as_ref(),
                                ))
                                .status(if partial {
                                    ResultStatus::Partial
                                } else {
                                    ResultStatus::Ok
                                });
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!("scanned {}", repo.root.display());
                        println!("{} files", repo.files.len());
                        let generated = repo.files.iter().filter(|f| f.generated).count();
                        if generated > 0 {
                            println!("  generated: {generated}");
                        }
                        let mut counts = repo.language_counts();
                        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
                        for (lang, n) in counts {
                            println!("  {:<20} {}", lang.name(), n);
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error scanning {}: {e}", path),
                ),
            }
        }
        Some("config") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            match config::ProjectConfig::discover(Path::new(&path)) {
                Ok(Some(c)) => {
                    if json {
                        let env = ResultEnvelope::new(
                            "config",
                            serde_json::json!({"path": path}),
                            serde_json::to_value(&c).unwrap_or_default(),
                        )
                        .snapshot(SnapshotInfo::for_path(&path, None));
                        println!("{}", env.to_json_string_pretty());
                        return ExitCode::SUCCESS;
                    }
                    println!("config {}", c.path.display());
                    println!("  root: {}", c.root.display());
                    if let Some((gpath, _)) = &c.global_source {
                        println!("  global defaults: {}", gpath.display());
                    }
                    println!("  schema_version: {}", c.schema_version);
                    if c.root_marker {
                        println!("  root marker: true");
                    }
                    if !c.scan_extra_excludes.is_empty() {
                        println!("  scan.extra_excludes:");
                        for p in &c.scan_extra_excludes {
                            println!("    {p}");
                        }
                    }
                    if !c.scan_include_generated {
                        println!("  scan.include_generated: false");
                    }
                    if !c.scan_generated_dirs.is_empty() {
                        println!("  scan.generated_dirs:");
                        for p in &c.scan_generated_dirs {
                            println!("    {p}");
                        }
                    }
                    if let Some(v) = &c.analysis_default_variant {
                        println!("  analysis.default_variant: {}", v.to_canonical_string());
                    }
                    if let Some(list) = &c.analysis_enabled {
                        println!("  analysis.enabled: {}", list.join(", "));
                    }
                    for w in &c.warnings {
                        println!("  warning: {w}");
                    }
                    ExitCode::SUCCESS
                }
                Ok(None) => {
                    println!("no {} found at or above {}", config::CONFIG_FILE_NAME, path);
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "internal_error",
                    ErrorClass::Internal,
                    format!("error: {e}"),
                ),
            }
        }
        Some("build") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut overrides = BTreeMap::new();
            let mut json = false;
            let mut rest = args.peekable();
            while let Some(arg) = rest.next() {
                if arg == "--json" {
                    json = true;
                } else if arg == "--set" {
                    match rest.next().as_deref().and_then(|kv| kv.split_once('=')) {
                        Some((k, v)) => {
                            overrides.insert(k.to_string(), v.to_string());
                        }
                        None => usage(),
                    }
                } else {
                    usage();
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match build::parse_makefile(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "build",
                            serde_json::json!({"makefile": path, "overrides": overrides}),
                            &path,
                            &model,
                        );
                    }
                    println!("makefile {}", model.makefile.display());
                    println!(
                        "{} variables, {} targets, {} pattern rules",
                        model.variables.len(),
                        model.targets.len(),
                        model.pattern_rules.len()
                    );
                    for name in model.variables.keys() {
                        let value = model.effective_value(name, &overrides);
                        println!("  var {:<16} = {}", name, value);
                    }
                    for target in model.targets.values() {
                        let prereqs = model.expanded_prerequisites(&target.name, &overrides);
                        println!(
                            "  target {:<24}{} <- {}",
                            target.name,
                            if target.phony { " (phony)" } else { "" },
                            prereqs.join(", ")
                        );
                        for line in &target.recipe {
                            println!("      \t{line}");
                        }
                        for var in target.variables.values() {
                            println!("      var {} = {}", var.name, var.value);
                        }
                    }
                    for rule in &model.pattern_rules {
                        println!(
                            "  pattern {:<22} <- {}",
                            rule.target_pattern,
                            rule.prerequisites.join(", ")
                        );
                        for line in &rule.recipe {
                            println!("      \t{line}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("cargo") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match cargo::parse_cargo_toml(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "cargo",
                            serde_json::json!({"manifest": path}),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    match (&model.package_name, &model.package_version) {
                        (Some(n), Some(v)) => println!("package {n} v{v}"),
                        (Some(n), None) => println!("package {n}"),
                        (None, _) => println!("virtual manifest (no [package])"),
                    }
                    if let Some(e) = &model.package_edition {
                        println!("edition {e}");
                    }
                    if let Some(r) = &model.package_rust_version {
                        println!("rust-version {r}");
                    }
                    for (k, v) in &model.package_inherited {
                        println!("package.{k}: {v} (workspace)");
                    }
                    if !model.workspace_members.is_empty() {
                        println!("workspace members: {}", model.workspace_members.join(", "));
                        if !model.workspace_member_dirs.is_empty() {
                            let dirs: Vec<String> = model
                                .workspace_member_dirs
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect();
                            println!("  resolved: {}", dirs.join(", "));
                        }
                        for m in &model.workspace_unmatched_members {
                            println!("  warning: member '{m}' matched no package directory");
                        }
                    }
                    println!("{} targets", model.targets.len());
                    for t in &model.targets {
                        let req = if t.required_features.is_empty() {
                            String::new()
                        } else {
                            format!("  [requires {}]", t.required_features.join(", "))
                        };
                        println!(
                            "  {:<8} {:<20} {}{}",
                            t.kind.name(),
                            t.name,
                            t.path.display(),
                            req
                        );
                    }
                    let normal = model.dependencies_of(cargo::DepKind::Normal).count();
                    let dev = model.dependencies_of(cargo::DepKind::Dev).count();
                    let build_deps = model.dependencies_of(cargo::DepKind::Build).count();
                    let optional = model.dependencies.iter().filter(|d| d.optional).count();
                    println!(
                        "{} dependencies ({normal} normal, {dev} dev, {build_deps} build, {optional} optional)",
                        model.dependencies.len()
                    );
                    for d in &model.dependencies {
                        let mut suffix = String::new();
                        if let Some(t) = &d.target {
                            suffix.push_str(" [");
                            suffix.push_str(t);
                            suffix.push(']');
                        }
                        if d.optional {
                            suffix.push_str(" (optional)");
                        }
                        if d.workspace_inherited {
                            suffix.push_str(" (workspace)");
                        }
                        if let Some(p) = &d.package {
                            suffix.push_str(&format!(" (package {p})"));
                        }
                        if let Some(r) = &d.registry {
                            suffix.push_str(&format!(" (registry {r})"));
                        }
                        if let Some(p) = &d.patch {
                            suffix.push_str(&format!(" (patch -> {})", source_desc(&p.source)));
                            match d.patch_version_compatible {
                                Some(true) => suffix.push_str(", compatible"),
                                Some(false) => suffix.push_str(", INCOMPATIBLE"),
                                None => {}
                            }
                        }
                        println!(
                            "  {:<10} {:<24}{}{}",
                            d.kind.name(),
                            d.name,
                            source_desc(&d.source),
                            suffix
                        );
                    }
                    println!("{} features", model.features.len());
                    for (name, vals) in &model.features {
                        println!("  {name} = {}", vals.join(", "));
                    }
                    if !model.patches.is_empty() {
                        println!("{} patches", model.patches.len());
                        for p in &model.patches {
                            println!(
                                "  {:<12} {:<20} -> {}",
                                p.registry,
                                p.name,
                                source_desc(&p.source)
                            );
                        }
                        if !model.unused_patches.is_empty() {
                            println!("{} unused patches", model.unused_patches.len());
                            for p in &model.unused_patches {
                                println!(
                                    "  warning: {} {} -> {}",
                                    p.registry,
                                    p.name,
                                    source_desc(&p.source)
                                );
                            }
                        }
                    }
                    if !model.profiles.is_empty() {
                        println!("{} profiles", model.profiles.len());
                        for (name, settings) in &model.profiles {
                            let flat: Vec<String> =
                                settings.iter().map(|(k, v)| format!("{k}={v}")).collect();
                            println!("  {name}: {}", flat.join(", "));
                        }
                        for (name, overrides) in &model.profile_overrides {
                            for (spec, settings) in overrides {
                                let flat: Vec<String> =
                                    settings.iter().map(|(k, v)| format!("{k}={v}")).collect();
                                println!("  {name} override {spec}: {}", flat.join(", "));
                            }
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("cmake") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            let mut platform: Option<String> = None;
            let args_iter = args.by_ref();
            while let Some(arg) = args_iter.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--platform" => {
                        platform = args_iter.next();
                        if platform.is_none() {
                            usage();
                        }
                    }
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match cmake::parse_cmake_with_platform(Path::new(&path), platform.as_deref()) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "cmake",
                            serde_json::json!({"manifest": path, "platform": platform}),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    if let Some(v) = &model.min_version {
                        println!("cmake_minimum_required {v}");
                    }
                    if let Some(p) = &model.project_name {
                        println!("project {p}");
                    }
                    for (k, v) in &model.platform_vars {
                        println!("  platform {:<24} = {v}", k);
                    }
                    println!("{} targets", model.targets.len());
                    for t in &model.targets {
                        println!(
                            "  {:<11} {:<20} {} sources",
                            t.kind.name(),
                            t.name,
                            t.sources.len()
                        );
                        for s in &t.sources {
                            println!("      {s}");
                        }
                        if !t.link_libraries.is_empty() {
                            println!("      links: {}", t.link_libraries.join(", "));
                        }
                        if !t.include_directories.is_empty() {
                            println!("      includes: {}", t.include_directories.join(", "));
                        }
                    }
                    println!("{} generated artifacts", model.generated.len());
                    for g in &model.generated {
                        println!("  outputs: {}", g.outputs.join(", "));
                        println!("    command: {}", g.command.join(" "));
                        println!("    depends: {}", g.depends_on.join(", "));
                    }
                    println!("{} variables", model.variables.len());
                    for (name, value) in &model.variables {
                        println!("  var {name} = {value}");
                    }
                    if !model.cache_variables.is_empty() {
                        println!("{} cache variables", model.cache_variables.len());
                        for (name, value) in &model.cache_variables {
                            println!("  cache {name} = {value}");
                        }
                    }
                    if !model.includes.is_empty() {
                        println!("{} includes", model.includes.len());
                        for i in &model.includes {
                            println!("  {i}");
                        }
                    }
                    if !model.subdirectories.is_empty() {
                        println!("{} subdirectories", model.subdirectories.len());
                        for d in &model.subdirectories {
                            println!("  {d}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("meson") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match meson::parse_meson(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "meson",
                            serde_json::json!({"manifest": path}),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    if let Some(p) = &model.project_name {
                        println!("project {p}");
                    }
                    if let Some(v) = &model.project_version {
                        println!("version {v}");
                    }
                    if !model.languages.is_empty() {
                        println!("languages {}", model.languages.join(", "));
                    }
                    println!("{} targets", model.targets.len());
                    for t in &model.targets {
                        println!(
                            "  {:<15} {:<20} {} sources{}",
                            t.kind.name(),
                            t.name,
                            t.sources.len(),
                            if t.install { "  [install]" } else { "" }
                        );
                        for s in &t.sources {
                            println!("      {s}");
                        }
                        if !t.outputs.is_empty() {
                            println!("      outputs: {}", t.outputs.join(", "));
                        }
                        if !t.inputs.is_empty() {
                            println!("      inputs: {}", t.inputs.join(", "));
                        }
                        if !t.command.is_empty() {
                            println!("      command: {}", t.command.join(" "));
                        }
                        if !t.include_directories.is_empty() {
                            println!("      includes: {}", t.include_directories.join(", "));
                        }
                        if !t.dependencies.is_empty() {
                            println!("      deps: {}", t.dependencies.join(", "));
                        }
                    }
                    if !model.configure_outputs.is_empty() {
                        println!("{} configure_file outputs", model.configure_outputs.len());
                        for o in &model.configure_outputs {
                            println!("  {o}");
                        }
                    }
                    if !model.subdirs.is_empty() {
                        println!("{} subdirs", model.subdirs.len());
                        for d in &model.subdirs {
                            println!("  {d}");
                        }
                    }
                    if !model.dependencies.is_empty() {
                        println!("{} dependencies", model.dependencies.len());
                        for d in &model.dependencies {
                            println!("  {d}");
                        }
                    }
                    if !model.run_commands.is_empty() {
                        println!("{} run_command calls", model.run_commands.len());
                        for c in &model.run_commands {
                            let mut line = format!("  {} {}", c.program, c.args.join(" "));
                            line = line.trim_end().to_string();
                            if c.check {
                                line.push_str("  [check]");
                            }
                            if c.capture {
                                line.push_str("  [capture]");
                            }
                            println!("{line}");
                        }
                    }
                    if !model.generators.is_empty() {
                        println!("{} generators", model.generators.len());
                        for g in &model.generators {
                            println!("  {}", g.script);
                            if !g.arguments.is_empty() {
                                println!("      args: {}", g.arguments.join(" "));
                            }
                            if !g.outputs.is_empty() {
                                println!("      outputs: {}", g.outputs.join(", "));
                            }
                        }
                    }
                    if !model.options.is_empty() {
                        let from = model
                            .options_file
                            .as_deref()
                            .map(|f| format!(" ({f})"))
                            .unwrap_or_default();
                        println!("{} options{}", model.options.len(), from);
                        for o in &model.options {
                            println!("  {:<20} {:<8} = {}", o.name, o.kind, o.value);
                        }
                    }
                    if !model.default_options.is_empty() {
                        println!("{} default_options", model.default_options.len());
                        for (k, v) in &model.default_options {
                            println!("  {k} = {v}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("maven") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match maven::parse_maven_pom(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "maven",
                            serde_json::json!({"manifest": path}),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    let coords = [
                        model.group_id.as_deref(),
                        model.artifact_id.as_deref(),
                        model.version.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(":");
                    if !coords.is_empty() {
                        println!("coordinates {coords}");
                    }
                    println!("packaging {}", model.packaging);
                    if let Some(n) = &model.name {
                        println!("name {n}");
                    }
                    if let Some(d) = &model.description {
                        println!("description {d}");
                    }
                    if let Some(p) = &model.parent {
                        let pc = [
                            p.group_id.as_deref(),
                            p.artifact_id.as_deref(),
                            p.version.as_deref(),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(":");
                        println!("parent {pc}");
                    }
                    if !model.modules.is_empty() {
                        println!("{} modules", model.modules.len());
                        for m in &model.modules {
                            println!("  {m}");
                        }
                        for d in &model.module_dirs {
                            println!("  resolved {}", d.display());
                        }
                        for m in &model.unmatched_modules {
                            println!("  unmatched {m}");
                        }
                    }
                    println!("{} dependencies", model.dependencies.len());
                    for d in &model.dependencies {
                        let mut line = format!(
                            "  [{:<28}] {}:{}",
                            d.section.name(),
                            d.group_id,
                            d.artifact_id
                        );
                        if let Some(v) = &d.version {
                            line.push_str(&format!(":{v}"));
                        }
                        if d.scope != "compile" {
                            line.push_str(&format!(" scope={}", d.scope));
                        }
                        if d.optional {
                            line.push_str(" optional");
                        }
                        if d.dep_type != "jar" {
                            line.push_str(&format!(" type={}", d.dep_type));
                        }
                        if let Some(c) = &d.classifier {
                            line.push_str(&format!(" classifier={c}"));
                        }
                        if !d.exclusions.is_empty() {
                            line.push_str(&format!(" excl={}", d.exclusions.join(",")));
                        }
                        println!("{line}");
                    }
                    if !model.properties.is_empty() {
                        println!("{} properties", model.properties.len());
                        for (k, v) in &model.properties {
                            println!("  {k} = {v}");
                        }
                    }
                    if !model.profiles.is_empty() {
                        println!("{} profiles", model.profiles.len());
                        for p in &model.profiles {
                            println!(
                                "  {} ({} deps, {} dm, {} props)",
                                p.id,
                                p.dependencies.len(),
                                p.dependency_management.len(),
                                p.properties.len()
                            );
                            for a in &p.activation {
                                println!("      activation: {a}");
                            }
                        }
                    }
                    if !model.build_plugins.is_empty() {
                        println!("{} build plugins", model.build_plugins.len());
                        for p in &model.build_plugins {
                            println!(
                                "  {}:{}{}",
                                p.group_id,
                                p.artifact_id,
                                p.version
                                    .as_deref()
                                    .map(|v| format!(":{v}"))
                                    .unwrap_or_default()
                            );
                        }
                    }
                    if !model.repositories.is_empty() {
                        println!("{} repositories", model.repositories.len());
                        for r in &model.repositories {
                            println!(
                                "  {} {}",
                                r.id.as_deref().unwrap_or("-"),
                                r.url.as_deref().unwrap_or("-")
                            );
                        }
                    }
                    if !model.plugin_repositories.is_empty() {
                        println!("{} plugin repositories", model.plugin_repositories.len());
                        for r in &model.plugin_repositories {
                            println!(
                                "  {} {}",
                                r.id.as_deref().unwrap_or("-"),
                                r.url.as_deref().unwrap_or("-")
                            );
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("gradle") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match gradle::parse_gradle(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "gradle",
                            serde_json::json!({"manifest": path}),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    if model.kotlin_dsl {
                        println!("kotlin-dsl true");
                    }
                    if let Some(g) = &model.group {
                        println!("group {g}");
                    }
                    if let Some(v) = &model.version {
                        println!("version {v}");
                    }
                    if let Some(a) = &model.archives_name {
                        println!("archivesName {a}");
                    }
                    if let Some(j) = &model.java_version {
                        println!("javaVersion {j}");
                    }
                    if !model.plugins.is_empty() {
                        println!("{} plugins", model.plugins.len());
                        for p in &model.plugins {
                            println!(
                                "  {}{}{}{}",
                                p.id,
                                p.version
                                    .as_deref()
                                    .map(|v| format!(" version {v}"))
                                    .unwrap_or_default(),
                                if p.apply { "" } else { "  [apply false]" },
                                if p.legacy_apply {
                                    "  [apply plugin]"
                                } else {
                                    ""
                                },
                            );
                        }
                    }
                    if !model.repositories.is_empty() {
                        println!("{} repositories", model.repositories.len());
                        for r in &model.repositories {
                            println!("  {r}");
                        }
                    }
                    println!("{} dependencies", model.dependencies.len());
                    for d in &model.dependencies {
                        let coords = if d.group.is_empty() && d.name.is_empty() {
                            d.notation.clone()
                        } else {
                            format!(
                                "{}:{}{}",
                                d.group,
                                d.name,
                                d.version
                                    .as_deref()
                                    .map(|v| format!(":{v}"))
                                    .unwrap_or_default()
                            )
                        };
                        println!(
                            "  {:<10} {:<28} {:<6} {}",
                            d.kind.name(),
                            d.configuration,
                            coords,
                            if d.notation_kind == gradle::GradleNotation::String {
                                String::new()
                            } else {
                                format!("({:?})", d.notation_kind)
                            }
                        );
                    }
                    if !model.source_dirs.is_empty() {
                        println!("{} source dirs", model.source_dirs.len());
                        for s in &model.source_dirs {
                            println!("  {} {}: {}", s.source_set, s.kind, s.dirs.join(", "));
                        }
                    }
                    if !model.tasks.is_empty() {
                        println!("{} tasks", model.tasks.len());
                        for t in &model.tasks {
                            println!("  {t}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("package") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            let mut node_version: Option<String> = None;
            let mut run_script: Option<String> = None;
            let argv = args.by_ref();
            while let Some(arg) = argv.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--node" => match argv.next() {
                        Some(v) => node_version = Some(v),
                        None => usage(),
                    },
                    "--run" => match argv.next() {
                        Some(v) => run_script = Some(v),
                        None => usage(),
                    },
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match package_json::parse_package_json(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "package",
                            serde_json::json!({
                                "manifest": path,
                                "node": node_version,
                                "run": run_script,
                            }),
                            &path,
                            &model,
                        );
                    }
                    println!("manifest {}", model.manifest.display());
                    match (&model.name, &model.version) {
                        (Some(n), Some(v)) => println!("package {n} v{v}"),
                        (Some(n), None) => println!("package {n}"),
                        (None, _) => println!("(no name field)"),
                    }
                    if model.private {
                        println!("private");
                    }
                    if let Some(t) = &model.module_type {
                        println!("type {t}");
                    }
                    if let Some(d) = &model.description {
                        println!("description {d}");
                    }
                    if let Some(l) = &model.license {
                        println!("license {l}");
                    }
                    for (label, entry) in [
                        ("main", &model.main),
                        ("module", &model.module),
                        ("types", &model.types),
                    ] {
                        if let Some(e) = entry {
                            println!("{label} {e}");
                        }
                    }
                    if !model.bin.is_empty() {
                        println!("{} bin entries", model.bin.len());
                        for (name, target) in &model.bin {
                            println!("  {name} -> {target}");
                        }
                    }
                    println!("{} scripts", model.scripts.len());
                    for (name, cmd) in &model.scripts {
                        println!("  {name}: {cmd}");
                    }
                    for kind in [
                        package_json::DepKind::Normal,
                        package_json::DepKind::Dev,
                        package_json::DepKind::Peer,
                        package_json::DepKind::Optional,
                    ] {
                        let deps: Vec<_> = model.dependencies_of(kind).collect();
                        if deps.is_empty() {
                            continue;
                        }
                        println!("{} {}", deps.len(), kind.name());
                        for d in deps {
                            let spec_kind = d.spec_kind();
                            let tag = if spec_kind == package_json::DepSpecKind::SemverRange {
                                String::new()
                            } else {
                                format!("  [{}]", spec_kind.name())
                            };
                            println!("  {:<28} {}{}", d.name, d.spec, tag);
                        }
                    }
                    if !model.workspaces.is_empty() {
                        println!(
                            "{} workspaces: {}",
                            model.workspaces.len(),
                            model.workspaces.join(", ")
                        );
                        for d in &model.workspace_dirs {
                            println!("  resolved: {}", d.display());
                        }
                    }
                    if !model.engines.is_empty() {
                        println!("{} engines", model.engines.len());
                        for (name, range) in &model.engines {
                            println!("  {name} {range}");
                        }
                    }
                    let with_node = |ctx: package_json::ResolutionContext| match &node_version {
                        Some(v) => ctx.with_version("node", v),
                        None => ctx,
                    };
                    let resolutions = [
                        (
                            "import",
                            with_node(package_json::ResolutionContext::node_import()),
                        ),
                        (
                            "require",
                            with_node(package_json::ResolutionContext::node_require()),
                        ),
                    ];
                    for (label, map) in [("exports", &model.exports), ("imports", &model.imports)] {
                        if let Some(map) = map {
                            println!("{}: {} entries", label, map.entries.len());
                            for (key, target) in &map.entries {
                                println!("  {key} -> {}", target.summary());
                                // For pattern keys, probe with a
                                // concrete request (`*` -> `x`).
                                let probe = if key.contains('*') {
                                    key.replacen('*', "x", 1)
                                } else {
                                    key.clone()
                                };
                                if key.contains('*') {
                                    for (ctx_name, ctx) in resolutions.iter() {
                                        let resolved = map
                                            .resolve(&probe, ctx)
                                            .map(|r| r.summary())
                                            .unwrap_or_else(|| "absent".to_string());
                                        println!("    {ctx_name} e.g. {probe}: {resolved}");
                                    }
                                }
                                if matches!(
                                    target,
                                    package_json::ExportTarget::Conditions(_)
                                        | package_json::ExportTarget::Fallbacks(_)
                                ) {
                                    for (ctx_name, ctx) in resolutions.iter() {
                                        let resolved = map
                                            .resolve(&probe, ctx)
                                            .map(|r| r.summary())
                                            .unwrap_or_else(|| "absent".to_string());
                                        println!("    {ctx_name}: {resolved}");
                                    }
                                }
                            }
                        }
                    }
                    if let Some(name) = &run_script {
                        let seq = model.script_sequence(name);
                        if seq.is_empty() {
                            println!("run {name}: (no matching scripts)");
                        } else {
                            println!("run {name}: {}", seq.join(" -> "));
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("compile-commands") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            let db_path = match compile_commands::find_compile_commands(Path::new(&path)) {
                Some(p) => p,
                None => {
                    return cli_error(
                        json,
                        "not_found",
                        ErrorClass::NotFound,
                        format!("error: no compile_commands.json found at {}", path),
                    );
                }
            };
            match compile_commands::parse_compile_commands(&db_path) {
                Ok(db) => {
                    if json {
                        let root = db.database.display().to_string();
                        return print_model_json(
                            "compile-commands",
                            serde_json::json!({"path": path, "database": root}),
                            &root,
                            &db,
                        );
                    }
                    println!("database {}", db.database.display());
                    println!(
                        "{} entries, {} skipped",
                        db.entries.len(),
                        db.skipped_entries
                    );
                    for e in &db.entries {
                        println!("  file {}", e.resolved_file().display());
                        println!("    compiler {}", e.compiler().unwrap_or("(none)"));
                        if let Some(std) = &e.std {
                            println!("    std {std}");
                        }
                        if !e.defines.is_empty() {
                            println!("    defines {}", e.defines.join(", "));
                        }
                        if !e.include_dirs.is_empty() {
                            println!("    includes {}", e.include_dirs.join(", "));
                        }
                        println!("    argv: {}", e.arguments.join(" "));
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", db_path.display()),
                ),
            }
        }
        Some("cmake-presets") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            let presets_path = match cmake_presets::find_cmake_presets(Path::new(&path)) {
                Some(p) => p,
                None => {
                    return cli_error(
                        json,
                        "not_found",
                        ErrorClass::NotFound,
                        format!("error: no CMakePresets.json found at {}", path),
                    );
                }
            };
            match cmake_presets::parse_cmake_presets(&presets_path) {
                Ok(presets) => {
                    if json {
                        let root = presets.file.display().to_string();
                        return print_model_json(
                            "cmake-presets",
                            serde_json::json!({"path": path, "file": root}),
                            &root,
                            &presets,
                        );
                    }
                    println!("presets {}", presets.file.display());
                    if let Some(v) = presets.version {
                        println!("  schema version {v}");
                    }
                    println!(
                        "{} configure, {} build, {} test, {} workflow presets, {} skipped",
                        presets.configure_presets.len(),
                        presets.build_presets.len(),
                        presets.test_presets.len(),
                        presets.workflow_presets.len(),
                        presets.skipped_entries
                    );
                    for p in &presets.configure_presets {
                        println!("  configure {}", p.name);
                        if let Some(g) = &p.generator {
                            println!("    generator {g}");
                        }
                        if let Some(b) = &p.binary_dir {
                            println!("    binaryDir {b}");
                        }
                        if !p.cache_variables.is_empty() {
                            let vars: Vec<String> = p
                                .cache_variables
                                .iter()
                                .map(|(k, v)| format!("{k}={v}"))
                                .collect();
                            println!("    cacheVariables {}", vars.join(", "));
                        }
                        if !p.inherits.is_empty() {
                            println!("    inherits {}", p.inherits.join(", "));
                        }
                    }
                    for p in &presets.build_presets {
                        println!(
                            "  build {} (configurePreset: {}, configuration: {})",
                            p.name,
                            p.configure_preset.as_deref().unwrap_or("-"),
                            p.configuration.as_deref().unwrap_or("-")
                        );
                    }
                    for p in &presets.test_presets {
                        println!(
                            "  test {} (configurePreset: {}, configuration: {})",
                            p.name,
                            p.configure_preset.as_deref().unwrap_or("-"),
                            p.configuration.as_deref().unwrap_or("-")
                        );
                    }
                    for p in &presets.workflow_presets {
                        println!("  workflow {}", p.name);
                        for s in &p.steps {
                            println!("    {}: {}", s.kind, s.name);
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", presets_path.display()),
                ),
            }
        }
        Some("versions") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut json = false;
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--json" => json = true,
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "versions") {
                return ExitCode::SUCCESS;
            }
            match versions::detect_versions(Path::new(&path)) {
                Ok(found) => {
                    if json {
                        let doc: Vec<_> = found
                            .iter()
                            .map(|v| {
                                serde_json::json!({
                                    "name": v.name,
                                    "version": v.version,
                                    "kind": v.kind.name(),
                                    "source": v.source,
                                })
                            })
                            .collect();
                        let env = ResultEnvelope::new(
                            "versions",
                            serde_json::json!({"path": path, "db": db_path, "variant": variant.to_canonical_string()}),
                            serde_json::Value::Array(doc),
                        )
                        .snapshot(SnapshotInfo::for_path_with_config(&path, Some(&variant), cfg.as_ref()));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!("{} version declarations", found.len());
                        for v in &found {
                            println!(
                                "  {:<8} {:<24} {:<10} {}",
                                v.name,
                                v.version,
                                v.kind.name(),
                                v.source.display()
                            );
                        }
                    }
                    if let Some(p) = &db_path {
                        match FactStore::open(Path::new(p)) {
                            Ok(store) => {
                                let root = Path::new(&path);
                                // Replace-on-rerun, variant-scoped:
                                // version facts are stored under the
                                // single invocation variant, so drop
                                // only prior facts under this variant
                                // before inserting fresh ones — facts
                                // stored under other variants remain
                                // valid.
                                if let Err(e) = store.delete_for_source_and_variant(
                                    "version-detection",
                                    &path,
                                    &variant,
                                ) {
                                    return cli_error(
                                        json,
                                        "parse_failed",
                                        ErrorClass::AnalysisFailed,
                                        format!("error invalidating prior facts: {e}"),
                                    );
                                }
                                for v in &found {
                                    let mut assumptions =
                                        vec![format!("declared in repository {}", root.display())];
                                    if let Some(c) = &cfg {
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
                                    if let Err(e) = store.insert_with_variant(&fact, &variant) {
                                        return cli_error(
                                            json,
                                            "store_error",
                                            ErrorClass::Internal,
                                            format!("error storing fact: {e}"),
                                        );
                                    }
                                }
                                eprintln!("facts stored in {p}");
                            }
                            Err(e) => {
                                return cli_error(
                                    json,
                                    "store_error",
                                    ErrorClass::Internal,
                                    format!("error opening fact store {p}: {e}"),
                                );
                            }
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error scanning {}: {e}", path),
                ),
            }
        }
        Some("deps") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut json = false;
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--json" => json = true,
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "versions") {
                return ExitCode::SUCCESS;
            }
            match deps::detect_dependencies(Path::new(&path)) {
                Ok(found) => {
                    if json {
                        let doc: Vec<_> = found
                            .iter()
                            .map(|d| {
                                serde_json::json!({
                                    "name": d.name,
                                    "version": d.version,
                                    "ecosystem": d.ecosystem,
                                    "source": d.source,
                                })
                            })
                            .collect();
                        let env = ResultEnvelope::new(
                            "deps",
                            serde_json::json!({"path": path, "db": db_path, "variant": variant.to_canonical_string()}),
                            serde_json::Value::Array(doc),
                        )
                        .snapshot(SnapshotInfo::for_path_with_config(&path, Some(&variant), cfg.as_ref()));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!("{} dependency versions", found.len());
                        for d in &found {
                            println!(
                                "  {:<8} {:<28} {:<24} {}",
                                d.ecosystem,
                                d.name,
                                d.version,
                                d.source.display()
                            );
                        }
                    }
                    if let Some(p) = &db_path {
                        match FactStore::open(Path::new(p)) {
                            Ok(store) => {
                                let root = Path::new(&path);
                                // Replace-on-rerun, variant-scoped —
                                // same policy as `strata versions`.
                                if let Err(e) = store.delete_for_source_and_variant(
                                    "dependency-detection",
                                    &path,
                                    &variant,
                                ) {
                                    return cli_error(
                                        json,
                                        "parse_failed",
                                        ErrorClass::AnalysisFailed,
                                        format!("error invalidating prior facts: {e}"),
                                    );
                                }
                                for d in &found {
                                    let mut assumptions =
                                        vec![format!("detected in repository {}", root.display())];
                                    if let Some(c) = &cfg {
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
                                    if let Err(e) = store.insert_with_variant(&fact, &variant) {
                                        return cli_error(
                                            json,
                                            "store_error",
                                            ErrorClass::Internal,
                                            format!("error storing fact: {e}"),
                                        );
                                    }
                                }
                                eprintln!("facts stored in {p}");
                            }
                            Err(e) => {
                                return cli_error(
                                    json,
                                    "store_error",
                                    ErrorClass::Internal,
                                    format!("error opening fact store {p}: {e}"),
                                );
                            }
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error scanning {}: {e}", path),
                ),
            }
        }
        Some("generated") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if engine_disabled(&cfg, "build-model") {
                return ExitCode::SUCCESS;
            }
            match build::parse_makefile(Path::new(&path)) {
                Ok(model) => {
                    if json {
                        return print_model_json(
                            "generated",
                            serde_json::json!({"makefile": path}),
                            &path,
                            &model,
                        );
                    }
                    println!("makefile {}", model.makefile.display());
                    println!("{} generated artifacts", model.generated_artifacts.len());
                    for artifact in &model.generated_artifacts {
                        println!("  {}", artifact.output_path.display());
                        println!("    generator: {}", artifact.generator);
                        println!(
                            "    inputs: {}",
                            artifact
                                .inputs
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        if !artifact.config_vars.is_empty() {
                            println!("    config vars: {}", artifact.config_vars.join(", "));
                        }
                        if !artifact.range_mappings.is_empty() {
                            println!(
                                "    range mappings: {} entries",
                                artifact.range_mappings.len()
                            );
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "parse_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error parsing {}: {e}", path),
                ),
            }
        }
        Some("symbols") => {
            let Some(path) = args.next() else {
                usage();
            };
            let path = Path::new(&path);
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let ext = path.extension().and_then(|e| e.to_str());
            let result = match ext {
                Some("py") => {
                    PythonFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("go") => {
                    GoFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("c") | Some("h") => {
                    CFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh") | Some("hxx") => {
                    CppFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
                    JsFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
                    TsFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                Some("java") => {
                    JavaFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
                }
                _ => RustFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments())),
            };
            match result {
                Ok((has_error, symbols, _comments)) => {
                    if has_error {
                        eprintln!("warning: {} contains syntax errors", path.display());
                    }
                    if json {
                        let doc = serde_json::json!({
                            "file": path.display().to_string(),
                            "has_error": has_error,
                            "symbols": symbols,
                        });
                        let env = ResultEnvelope::new(
                            "symbols",
                            serde_json::json!({"file": path.display().to_string()}),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path(&path.display().to_string(), None))
                        .status(if has_error {
                            ResultStatus::Partial
                        } else {
                            ResultStatus::Ok
                        });
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        for sym in symbols {
                            print_symbol(&sym);
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "io_error",
                    ErrorClass::Internal,
                    format!("error reading {}: {e}", path.display()),
                ),
            }
        }
        Some("dataflow") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut cache_dir: Option<String> = None;
            let mut analysis = "reaching-definitions".to_string();
            let mut variant = configured_variant(Path::new(&path));
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--cache" => match args.next() {
                        Some(d) => cache_dir = Some(d),
                        None => usage(),
                    },
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    "--analysis" => match args.next().as_deref() {
                        Some("reaching-definitions") => {
                            analysis = "reaching-definitions".to_string()
                        }
                        Some("liveness") => analysis = "liveness".to_string(),
                        Some("dead-stores") => analysis = "dead-stores".to_string(),
                        Some("use-def-chains") => analysis = "use-def-chains".to_string(),
                        Some("available-variables") => analysis = "available-variables".to_string(),
                        Some("available-definitions") => {
                            analysis = "available-definitions".to_string()
                        }
                        Some("available-expressions") => {
                            analysis = "available-expressions".to_string()
                        }
                        Some("constant-propagation") => {
                            analysis = "constant-propagation".to_string()
                        }
                        Some("unused-variables") => analysis = "unused-variables".to_string(),
                        Some("unreachable-blocks") => analysis = "unreachable-blocks".to_string(),
                        Some("branch-pruning") => analysis = "branch-pruning".to_string(),
                        Some("interval-analysis") => analysis = "interval-analysis".to_string(),
                        Some("taint-analysis") => analysis = "taint-analysis".to_string(),
                        _ => usage(),
                    },
                    _ => usage(),
                }
            }
            let path = Path::new(&path);
            let cfg = discover_config(path);
            let engine = format!("dataflow.{analysis}");
            if engine_disabled(&cfg, &engine) {
                return ExitCode::SUCCESS;
            }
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
                compile_commands::find_for_file(path)
                    .map(|(db, entry)| (entry.defined_macros(), db))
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
                    return ExitCode::FAILURE;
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
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening cache dir {}: {e}", d),
                        );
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
            let (graphs, parse_diags): (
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                        Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh")
                        | Some("hxx") => {
                            let file = match CppFile::parse(path) {
                                Ok(f) => f,
                                Err(e) => {
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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
                                    return cli_error(
                                        json,
                                        "io_error",
                                        ErrorClass::Internal,
                                        format!("error reading {}: {e}", path.display()),
                                    );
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

            let store = match &db_path {
                Some(p) => match FactStore::open(Path::new(p)) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening fact store {}: {e}", p),
                        );
                    }
                },
                None => None,
            };
            let mut provenance = Provenance {
                source: path.display().to_string(),
                producer: analysis.clone(),
                configuration: None,
                assumptions,
                certainty: Certainty::Likely,
                ..Default::default()
            };
            if let Some(c) = &cfg {
                provenance.assumptions.push(c.provenance_assumption());
            }
            if let Some((_, db)) = &compile_defines {
                provenance.assumptions.push(format!(
                    "compile-command defines applied from {} (first matching entry)",
                    db.display()
                ));
            }
            // Replace-on-rerun: drop this analysis's prior facts for the
            // file before inserting fresh ones (roadmap 2.3).
            if let Some(s) = &store {
                if let Err(e) = s.delete_for_source(&provenance.producer, &provenance.source) {
                    return cli_error(
                        json,
                        "parse_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error invalidating prior facts: {e}"),
                    );
                }
                // Parse diagnostics are file-level facts under a
                // dedicated producer so any dataflow run replaces the
                // previous set regardless of --analysis (2E/E3).
                const DIAG_PRODUCER: &str = "dataflow.parse";
                if let Err(e) = s.delete_for_source(DIAG_PRODUCER, &provenance.source) {
                    return cli_error(
                        json,
                        "parse_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error invalidating prior diagnostics: {e}"),
                    );
                }
                for d in &parse_diags {
                    let fact = Fact::Diagnostic {
                        diagnostic: d.clone(),
                        provenance: Provenance {
                            producer: DIAG_PRODUCER.to_string(),
                            certainty: Certainty::Certain,
                            ..provenance.clone()
                        },
                    };
                    if let Err(e) = s.insert_with_variant(&fact, &variant) {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error storing diagnostic: {e}"),
                        );
                    }
                }
            }

            // `--json`: collect per-function result payloads instead of
            // printing text; emitted as one document after all facts
            // are stored.
            let mut json_functions: Vec<serde_json::Value> = Vec::new();
            let mut json_total = 0usize;

            if analysis == "use-def-chains" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for c in &chains {
                        total += 1;
                        if !json {
                            println!(
                                "  def '{}' at {}:{} -> {} use(s)",
                                c.definition.variable,
                                c.definition.pos.row + 1,
                                c.definition.pos.col,
                                c.uses.len()
                            );
                            for u in &c.uses {
                                println!(
                                    "    <- use '{}' at {}:{}",
                                    u.variable,
                                    u.pos.row + 1,
                                    u.pos.col
                                );
                            }
                        }
                        if let Some(s) = &store {
                            let fact = Fact::UseDefChain {
                                analysis: analysis.clone(),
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
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} use-def chains", total);
                }
            } else if analysis == "dead-stores" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for d in &stores {
                        total += 1;
                        if !json {
                            println!(
                                "  dead store '{}' at {}:{}",
                                d.variable,
                                d.pos.row + 1,
                                d.pos.col
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::DeadStore {
                                analysis: analysis.clone(),
                                function: d.function.clone(),
                                variable: d.variable.clone(),
                                row: d.pos.row,
                                col: d.pos.col,
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} dead stores", total);
                }
            } else if analysis == "liveness" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for b in &live_blocks {
                        total += 1;
                        if !json {
                            println!(
                                "  block {}: in {{{}}} out {{{}}}",
                                b.block,
                                b.live_in.iter().cloned().collect::<Vec<_>>().join(", "),
                                b.live_out.iter().cloned().collect::<Vec<_>>().join(", ")
                            );
                            let fmt_set = |set: &std::collections::BTreeSet<String>| {
                                set.iter().cloned().collect::<Vec<_>>().join(", ")
                            };
                            for s in &b.stmts {
                                println!(
                                    "    stmt {}: in {{{}}} out {{{}}}",
                                    s.stmt,
                                    fmt_set(&s.live_in),
                                    fmt_set(&s.live_out)
                                );
                            }
                        }
                        if let Some(s) = &store {
                            let fact = Fact::Liveness {
                                analysis: analysis.clone(),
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
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} blocks with live variables", total);
                }
            } else if analysis == "available-variables" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for b in &avail_blocks {
                        total += 1;
                        if !json {
                            println!(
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
                        if let Some(s) = &store {
                            let fact = Fact::AvailableVariables {
                                analysis: analysis.clone(),
                                function: graph.name.clone(),
                                block: b.block,
                                available_in: b.available_in.iter().cloned().collect(),
                                available_out: b.available_out.iter().cloned().collect(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} blocks with available variables", total);
                }
            } else if analysis == "available-definitions" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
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
                            println!(
                                "  block {}: avail-defs-in {{{}}} avail-defs-out {{{}}}",
                                b.block,
                                fmt(&b.available_in),
                                fmt(&b.available_out)
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::AvailableDefinitions {
                                analysis: analysis.clone(),
                                function: graph.name.clone(),
                                block: b.block,
                                available_in: b.available_in.clone(),
                                available_out: b.available_out.clone(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} blocks with available definitions", total);
                }
            } else if analysis == "available-expressions" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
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
                            println!(
                                "  block {}: avail-expr-in {{{}}} avail-expr-out {{{}}}",
                                b.block,
                                fmt(&b.available_in),
                                fmt(&b.available_out)
                            );
                            for r in &b.recomputed {
                                println!("    recomputed '{}' at {}:{}", r.expr, r.row + 1, r.col);
                            }
                            for u in &b.expr_uses {
                                println!(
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
                        if let Some(s) = &store {
                            let fact = Fact::AvailableExpressions {
                                analysis: analysis.clone(),
                                function: graph.name.clone(),
                                block: b.block,
                                available_in: b.available_in.clone(),
                                available_out: b.available_out.clone(),
                                recomputed: b.recomputed.clone(),
                                expr_uses: b.expr_uses.clone(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} blocks with available expressions", total);
                }
            } else if analysis == "constant-propagation" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
                    let facts = constant_propagation(graph);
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
                        println!("function {}", graph.name);
                    }
                    for f in &facts {
                        total += 1;
                        if !json {
                            println!(
                                "  use '{}' at {}:{} = {}",
                                f.variable,
                                f.use_pos.row + 1,
                                f.use_pos.col,
                                f.value
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::ConstantPropagation {
                                analysis: analysis.clone(),
                                function: f.function.clone(),
                                variable: f.variable.clone(),
                                use_row: f.use_pos.row,
                                use_col: f.use_pos.col,
                                value: f.value.to_string(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} constant uses", total);
                }
            } else if analysis == "unused-variables" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for u in &unused {
                        total += 1;
                        if !json {
                            println!(
                                "  unused '{}' at {}:{}",
                                u.variable,
                                u.pos.row + 1,
                                u.pos.col
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::UnusedVariable {
                                analysis: analysis.clone(),
                                function: u.function.clone(),
                                variable: u.variable.clone(),
                                row: u.pos.row,
                                col: u.pos.col,
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} unused variables", total);
                }
            } else if analysis == "unreachable-blocks" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for u in &unreachable {
                        total += 1;
                        if !json {
                            println!("  unreachable block {}", u.block);
                        }
                        if let Some(s) = &store {
                            let fact = Fact::UnreachableBlock {
                                analysis: analysis.clone(),
                                function: u.function.clone(),
                                block: u.block,
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} unreachable blocks", total);
                }
            } else if analysis == "branch-pruning" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for d in &dead {
                        total += 1;
                        if !json {
                            println!(
                                "  dead branch {} -> {} (guard {:?} is false)",
                                d.from, d.to, d.guard
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::DeadBranch {
                                analysis: analysis.clone(),
                                function: d.function.clone(),
                                from: d.from,
                                to: d.to,
                                guard: d.guard.clone(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} dead branches", total);
                }
            } else if analysis == "interval-analysis" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for f in &facts {
                        total += 1;
                        if !json {
                            println!(
                                "  use '{}' at {}:{} in [{}, {}]",
                                f.variable,
                                f.use_pos.row + 1,
                                f.use_pos.col,
                                f.lo.map_or("-inf".to_string(), |v| v.to_string()),
                                f.hi.map_or("+inf".to_string(), |v| v.to_string()),
                            );
                        }
                        if let Some(s) = &store {
                            let fact = Fact::IntervalBound {
                                analysis: analysis.clone(),
                                function: f.function.clone(),
                                variable: f.variable.clone(),
                                use_row: f.use_pos.row,
                                use_col: f.use_pos.col,
                                lo: f.lo,
                                hi: f.hi,
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} bounded interval uses", total);
                }
            } else if analysis == "taint-analysis" {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for f in &facts {
                        total += 1;
                        if !json {
                            let src_desc: Vec<String> = f
                                .sources
                                .iter()
                                .map(|s| {
                                    format!("'{}'@{}:{}", s.variable, s.pos.row + 1, s.pos.col)
                                })
                                .collect();
                            println!(
                                "  use '{}' at {}:{} tainted by [{}]{}",
                                f.variable,
                                f.use_pos.row + 1,
                                f.use_pos.col,
                                src_desc.join(", "),
                                if f.truncated { ", ..." } else { "" },
                            );
                            if !f.call_context.is_empty() {
                                println!("    call context: {}", f.call_context.join(", "));
                            }
                        }
                        if let Some(s) = &store {
                            let fact = Fact::TaintedUse {
                                analysis: analysis.clone(),
                                function: f.function.clone(),
                                variable: f.variable.clone(),
                                use_row: f.use_pos.row,
                                use_col: f.use_pos.col,
                                sources: f.sources.clone(),
                                truncated: f.truncated,
                                call_context: f.call_context.clone(),
                                provenance: provenance.clone(),
                            };
                            if let Some(fact_variant) = &stored_variant {
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} tainted uses", total);
                }
            } else {
                let mut total = 0usize;
                for (graph, graph_variant) in &graphs {
                    let stored_variant = variant.merge(graph_variant);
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
                        println!("function {}", graph.name);
                    }
                    for r in &results {
                        total += 1;
                        if !json {
                            println!(
                                "  use '{}' at {}:{}",
                                r.variable,
                                r.use_pos.row + 1,
                                r.use_pos.col
                            );
                            if r.reaching.is_empty() {
                                println!("    <- no reaching definition");
                            }
                            for d in &r.reaching {
                                println!(
                                    "    <- def '{}' at {}:{}",
                                    d.variable,
                                    d.pos.row + 1,
                                    d.pos.col
                                );
                            }
                        }
                        if let Some(s) = &store {
                            let fact = Fact::ReachingDefinition {
                                analysis: analysis.clone(),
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
                                if let Err(e) = s.insert_with_variant(&fact, fact_variant) {
                                    return cli_error(
                                        json,
                                        "store_error",
                                        ErrorClass::Internal,
                                        format!("error storing fact: {e}"),
                                    );
                                }
                            }
                        }
                    }
                }
                if !json {
                    println!("{} reaching-definition results", total);
                }
            }
            if json {
                let doc = serde_json::json!({
                    "file": path.display().to_string(),
                    "analysis": analysis,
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
                println!("{}", env.to_json_string_pretty());
            } else if store.is_some() {
                println!("facts stored in {}", db_path.unwrap());
            }
            ExitCode::SUCCESS
        }
        Some("calls") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut callers_of: Option<String> = None;
            let mut cache_dir: Option<String> = None;
            let mut json = false;
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--callers-of" => match args.next() {
                        Some(v) => callers_of = Some(v),
                        None => usage(),
                    },
                    "--json" => json = true,
                    "--cache" => match args.next() {
                        Some(d) => cache_dir = Some(d),
                        None => usage(),
                    },
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    _ => usage(),
                }
            }
            let path = Path::new(&path);
            let cfg = discover_config(path);
            if engine_disabled(&cfg, "callgraph") {
                return ExitCode::SUCCESS;
            }
            let ext = path.extension().and_then(|e| e.to_str());
            let cache = match &cache_dir {
                Some(d) => match ContentCache::open(d) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening cache dir {d}: {e}"),
                        );
                    }
                },
                None => None,
            };
            let graph = match match &cache {
                Some(c) => calls::cached_call_graph(c, path),
                None => calls::build_call_graph(path),
            } {
                Ok(g) => g,
                Err(e) => {
                    return cli_error(
                        json,
                        "io_error",
                        ErrorClass::Internal,
                        format!("error loading {}: {e}", path.display()),
                    );
                }
            };
            if let Some(p) = &db_path {
                match FactStore::open(Path::new(p)) {
                    Ok(store) => {
                        let (producer, assumptions) = match ext {
                            Some("py") => {
                                ("python-call-graph", calls::PYTHON_CALL_GRAPH_ASSUMPTIONS)
                            }
                            Some("go") => ("go-call-graph", calls::GO_CALL_GRAPH_ASSUMPTIONS),
                            Some("c") | Some("h") => {
                                ("c-call-graph", calls::C_CALL_GRAPH_ASSUMPTIONS)
                            }
                            Some("cpp") | Some("cc") | Some("cxx") | Some("hpp") | Some("hh")
                            | Some("hxx") => ("cpp-call-graph", calls::CPP_CALL_GRAPH_ASSUMPTIONS),
                            Some("js") | Some("jsx") | Some("mjs") | Some("cjs") => {
                                ("js-call-graph", calls::JS_CALL_GRAPH_ASSUMPTIONS)
                            }
                            Some("ts") | Some("tsx") | Some("mts") | Some("cts") => {
                                ("ts-call-graph", calls::TS_CALL_GRAPH_ASSUMPTIONS)
                            }
                            Some("java") => ("java-call-graph", calls::JAVA_CALL_GRAPH_ASSUMPTIONS),
                            _ => ("rust-call-graph", calls::CALL_GRAPH_ASSUMPTIONS),
                        };
                        if let Err(e) = calls::store_call_edges(
                            &store,
                            path,
                            &graph,
                            producer,
                            assumptions,
                            &variant,
                            cfg.as_ref(),
                        ) {
                            return cli_error(
                                json,
                                "store_error",
                                ErrorClass::Internal,
                                format!("error storing facts: {e}"),
                            );
                        }
                        eprintln!("facts stored in {p}");
                    }
                    Err(e) => {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening fact store {p}: {e}"),
                        );
                    }
                }
            }
            if json {
                let doc = serde_json::json!({
                    "root": path.display().to_string(),
                    "callers_of": callers_of,
                    "graph": graph,
                });
                let env = ResultEnvelope::new(
                    "calls",
                    serde_json::json!({
                        "root": path.display().to_string(),
                        "callers_of": callers_of,
                        "variant": variant.to_canonical_string(),
                    }),
                    doc,
                )
                .snapshot(SnapshotInfo::for_path_with_config(
                    &path.display().to_string(),
                    Some(&variant),
                    cfg.as_ref(),
                ));
                println!("{}", env.to_json_string_pretty());
            } else {
                calls::print_call_graph(path, &graph, callers_of.as_deref());
            }
            ExitCode::SUCCESS
        }
        Some(cmd @ ("callers" | "callees")) => {
            let callers = cmd == "callers";
            let Some(db) = args.next() else {
                usage();
            };
            let Some(entity) = args.next() else {
                usage();
            };
            let mut json = false;
            let mut limit: Option<usize> = None;
            let mut cursor: Option<i64> = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--limit" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => limit = Some(n),
                        None => usage(),
                    },
                    "--cursor" => match args.next().and_then(|s| s.parse::<i64>().ok()) {
                        Some(n) => cursor = Some(n),
                        None => usage(),
                    },
                    _ => usage(),
                }
            }
            let store = match FactStore::open(Path::new(&db)) {
                Ok(s) => s,
                Err(e) => {
                    return cli_error(
                        json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error opening fact store {db}: {e}"),
                    );
                }
            };
            let (edges, next_cursor) = match if callers {
                store.callers_of_page(&entity, cursor, limit)
            } else {
                store.callees_of_page(&entity, cursor, limit)
            } {
                Ok(p) => p,
                Err(e) => {
                    return cli_error(
                        json,
                        "analysis_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error querying fact store {db}: {e}"),
                    );
                }
            };
            if json {
                let values: Vec<serde_json::Value> = edges
                    .iter()
                    .filter_map(|f| {
                        if let Fact::CallEdge {
                            caller,
                            callee_text,
                            callee,
                            row,
                            col,
                            provenance,
                        } = f
                        {
                            Some(serde_json::json!({
                                "caller": caller,
                                "callee_text": callee_text,
                                "callee": callee,
                                "row": row,
                                "col": col,
                                "source": provenance.source,
                            }))
                        } else {
                            None
                        }
                    })
                    .collect();
                let doc = serde_json::json!({
                    "db": db,
                    "entity": entity,
                    "direction": if callers { "callers" } else { "callees" },
                    "edges": values,
                });
                let env = ResultEnvelope::new(
                    cmd,
                    serde_json::json!({
                        "db": db,
                        "entity": entity,
                        "direction": if callers { "callers" } else { "callees" },
                        "limit": limit,
                        "cursor": cursor,
                    }),
                    doc,
                )
                .snapshot(SnapshotInfo::for_path(&db, None))
                .page(PageInfo {
                    limit,
                    returned: edges.len(),
                    truncated: limit.is_some_and(|l| edges.len() >= l),
                    cursor: next_cursor.map(|c| c.to_string()),
                });
                println!("{}", env.to_json_string_pretty());
            } else {
                calls::print_stored_call_edges(&entity, &edges, callers);
            }
            ExitCode::SUCCESS
        }
        Some("reach") => {
            let (Some(db), Some(entity)) = (args.next(), args.next()) else {
                usage();
            };
            let mut callers = true;
            let mut depth = 8usize;
            let mut limit = 100usize;
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--callees" => callers = false,
                    "--depth" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => depth = n,
                        None => usage(),
                    },
                    "--limit" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => limit = n,
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let store = match FactStore::open(Path::new(&db)) {
                Ok(s) => s,
                Err(e) => {
                    return cli_error(
                        json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error opening fact store {db}: {e}"),
                    );
                }
            };
            match store.reachable(&entity, callers, depth, limit) {
                Ok(hits) => {
                    if json {
                        let values: Vec<serde_json::Value> = hits
                            .iter()
                            .map(|h| serde_json::json!({"entity": h.entity, "depth": h.depth}))
                            .collect();
                        let doc = serde_json::json!({
                            "db": db,
                            "entity": entity,
                            "direction": if callers { "callers" } else { "callees" },
                            "max_depth": depth,
                            "results": values,
                        });
                        let env = ResultEnvelope::new(
                            "reach",
                            serde_json::json!({
                                "db": db,
                                "entity": entity,
                                "direction": if callers { "callers" } else { "callees" },
                                "max_depth": depth,
                                "limit": limit,
                            }),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path(&db, None))
                        .page(PageInfo::bounded(Some(limit), hits.len()));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!(
                            "{} {} of {entity} (depth <= {depth})",
                            hits.len(),
                            if callers {
                                "transitive callers"
                            } else {
                                "transitive callees"
                            }
                        );
                        for h in &hits {
                            println!("  depth {:<3} {}", h.depth, h.entity);
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error querying fact store {db}: {e}"),
                ),
            }
        }
        Some("confirm") => {
            // Record a human confirmation/override of a concept
            // classification as a `concept_override` fact (2F/F5) —
            // stored separately from inferred `concept_classification`
            // facts with user-input provenance.
            let (Some(db), Some(entity), Some(concept)) = (args.next(), args.next(), args.next())
            else {
                usage();
            };
            let mut verdict: Option<String> = None;
            let mut note: Option<String> = None;
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--verdict" => match args.next().as_deref() {
                        Some(v @ ("match" | "candidate" | "rejected")) => {
                            verdict = Some(v.to_string())
                        }
                        _ => usage(),
                    },
                    "--note" => match args.next() {
                        Some(n) => note = Some(n),
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let Some(verdict) = verdict else {
                return cli_error(
                    json,
                    "usage",
                    ErrorClass::Usage,
                    "error: --verdict match|candidate|rejected is required",
                );
            };
            let store = match FactStore::open(Path::new(&db)) {
                Ok(s) => s,
                Err(e) => {
                    return cli_error(
                        json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error opening fact store {db}: {e}"),
                    );
                }
            };
            let fact = Fact::ConceptOverride {
                concept: concept.clone(),
                entity_id: entity.clone(),
                verdict: verdict.clone(),
                note: note.clone(),
                provenance: Provenance {
                    source: entity.clone(),
                    producer: "human-confirmation".to_string(),
                    source_kind: Some(strata_core::fact_store::SourceKind::UserInput),
                    certainty: Certainty::Certain,
                    ..Default::default()
                },
            };
            match store.insert(&fact) {
                Ok(_) => {
                    if json {
                        let doc = serde_json::json!({
                            "db": db,
                            "concept": concept,
                            "entity": entity,
                            "verdict": verdict,
                            "note": note,
                        });
                        let env = ResultEnvelope::new(
                            "confirm",
                            serde_json::json!({
                                "db": db,
                                "concept": concept,
                                "entity": entity,
                                "verdict": verdict,
                                "note": note,
                            }),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path(&db, None));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!("override recorded in {db}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error storing override: {e}"),
                ),
            }
        }
        Some("overrides") => {
            let Some(db) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let store = match FactStore::open(Path::new(&db)) {
                Ok(s) => s,
                Err(e) => {
                    return cli_error(
                        json,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error opening fact store {db}: {e}"),
                    );
                }
            };
            match store.query_by_type("concept_override") {
                Ok(facts) => {
                    if json {
                        let overrides: Vec<serde_json::Value> = facts
                            .iter()
                            .filter_map(|f| match f {
                                Fact::ConceptOverride {
                                    concept,
                                    entity_id,
                                    verdict,
                                    note,
                                    ..
                                } => Some(serde_json::json!({
                                    "concept": concept,
                                    "entity": entity_id,
                                    "verdict": verdict,
                                    "note": note,
                                })),
                                _ => None,
                            })
                            .collect();
                        let doc = serde_json::json!({"db": db, "overrides": overrides});
                        let env =
                            ResultEnvelope::new("overrides", serde_json::json!({"db": db}), doc)
                                .snapshot(SnapshotInfo::for_path(&db, None));
                        println!("{}", env.to_json_string_pretty());
                        return ExitCode::SUCCESS;
                    }
                    println!("{} concept overrides", facts.len());
                    for f in &facts {
                        if let Fact::ConceptOverride {
                            concept,
                            entity_id,
                            verdict,
                            note,
                            ..
                        } = f
                        {
                            let note_str = note.as_deref().unwrap_or("");
                            println!("  {verdict:<10} {concept:<24} {entity_id}  {note_str}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error querying fact store {db}: {e}"),
                ),
            }
        }
        Some("entities") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut cache_dir: Option<String> = None;
            let mut json = false;
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--cache" => match args.next() {
                        Some(d) => cache_dir = Some(d),
                        None => usage(),
                    },
                    "--json" => json = true,
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    _ => usage(),
                }
            }
            let path = Path::new(&path);
            let cfg = discover_config(path);
            if engine_disabled(&cfg, "entities") {
                return ExitCode::SUCCESS;
            }
            let cache = match &cache_dir {
                Some(d) => match ContentCache::open(d) {
                    Ok(c) => Some(c),
                    Err(e) => {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening cache dir {d}: {e}"),
                        );
                    }
                },
                None => None,
            };
            let store = match &db_path {
                Some(p) => match FactStore::open(Path::new(p)) {
                    Ok(s) => Some(s),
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
            match entities::extract_entities(
                path,
                store.as_ref(),
                &variant,
                cfg.as_ref(),
                cache.as_ref(),
            ) {
                Ok(summary) => {
                    if json {
                        let doc = serde_json::json!({
                            "root": path.display().to_string(),
                            "db": db_path,
                            "files": summary.files,
                            "entities": summary.entities,
                            "symbols": summary.symbols,
                            "imports": summary.imports,
                            "calls": summary.calls,
                        });
                        let env = ResultEnvelope::new(
                            "entities",
                            serde_json::json!({
                                "root": path.display().to_string(),
                                "db": db_path,
                                "variant": variant.to_canonical_string(),
                            }),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path_with_config(
                            &path.display().to_string(),
                            Some(&variant),
                            cfg.as_ref(),
                        ));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        println!("{} files", summary.files);
                        println!(
                            "{} entities, {} symbols, {} imports, {} call sites",
                            summary.entities, summary.symbols, summary.imports, summary.calls
                        );
                        if let Some(p) = &db_path {
                            println!("facts stored in {p}");
                        }
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error extracting entities for {}: {e}", path.display()),
                ),
            }
        }
        Some("concepts") => {
            let Some(first) = args.next() else {
                usage();
            };
            if first == "suites" {
                return concept_suites_command(args);
            }
            let path = first;
            let mut db_path: Option<String> = None;
            let mut export_path: Option<String> = None;
            let mut json = false;
            let mut definition_paths: Vec<PathBuf> = Vec::new();
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    "--definitions" => match args.next() {
                        Some(p) => definition_paths.push(PathBuf::from(p)),
                        None => usage(),
                    },
                    "--export" => match args.next() {
                        Some(p) => export_path = Some(p),
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let cfg = discover_config(Path::new(&path));
            if let Some(cfg) = &cfg {
                definition_paths.extend(cfg.concept_definition_paths());
            }
            let definitions = match concepts::load_definitions(&definition_paths) {
                Ok(d) => d,
                Err(e) => {
                    return cli_error(
                        json,
                        "io_error",
                        ErrorClass::Internal,
                        format!("error loading concept definitions: {e}"),
                    );
                }
            };
            if engine_disabled(&cfg, "concepts") {
                return ExitCode::SUCCESS;
            }
            let (classifications, entity_variants) =
                match concepts::classify_repository(Path::new(&path), &definitions) {
                    Ok(c) => c,
                    Err(e) => {
                        return cli_error(
                            json,
                            "analysis_failed",
                            ErrorClass::AnalysisFailed,
                            format!("error classifying {}: {e}", path),
                        );
                    }
                };
            if let Some(p) = &db_path {
                match FactStore::open(Path::new(p)) {
                    Ok(store) => {
                        if let Err(e) = concepts::store_classifications(
                            &store,
                            &classifications,
                            &variant,
                            &entity_variants,
                            cfg.as_ref(),
                            Path::new(&path),
                        ) {
                            return cli_error(
                                json,
                                "store_error",
                                ErrorClass::Internal,
                                format!("error storing facts: {e}"),
                            );
                        }
                        eprintln!("facts stored in {p}");
                    }
                    Err(e) => {
                        return cli_error(
                            json,
                            "store_error",
                            ErrorClass::Internal,
                            format!("error opening fact store {p}: {e}"),
                        );
                    }
                }
            }
            if let Some(p) = &export_path {
                match concepts::export_entities(Path::new(&path), &definitions) {
                    Ok(doc) => match serde_json::to_string_pretty(&doc) {
                        Ok(out) => {
                            if let Err(e) = fs::write(p, format!("{out}\n")) {
                                return cli_error(
                                    json,
                                    "io_error",
                                    ErrorClass::Internal,
                                    format!("error writing {p}: {e}"),
                                );
                            }
                            eprintln!("entities exported to {p}");
                        }
                        Err(e) => {
                            return cli_error(
                                json,
                                "serialization_failed",
                                ErrorClass::Internal,
                                format!("error serializing entities: {e}"),
                            );
                        }
                    },
                    Err(e) => {
                        return cli_error(
                            json,
                            "io_error",
                            ErrorClass::Internal,
                            format!("error exporting entities for {path}: {e}"),
                        );
                    }
                }
            }
            if json {
                match concepts::export_entities(Path::new(&path), &definitions) {
                    Ok(doc) => {
                        let env = ResultEnvelope::new(
                            "concepts",
                            serde_json::json!({
                                "path": path,
                                "variant": variant.to_canonical_string(),
                            }),
                            serde_json::to_value(&doc).unwrap_or_default(),
                        )
                        .snapshot(SnapshotInfo::for_path_with_config(
                            &path,
                            Some(&variant),
                            cfg.as_ref(),
                        ));
                        println!("{}", env.to_json_string_pretty());
                    }
                    Err(e) => {
                        return cli_error(
                            json,
                            "io_error",
                            ErrorClass::Internal,
                            format!("error exporting entities for {path}: {e}"),
                        );
                    }
                }
            } else {
                concepts::print_classifications(&classifications);
            }
            ExitCode::SUCCESS
        }
        Some("query") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut filter = strata_core::concepts::QueryFilter::default();
            let mut show_source = false;
            let mut json = false;
            let mut definition_paths: Vec<PathBuf> = Vec::new();
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--concept" => match args.next() {
                        Some(v) => filter.concept = Some(v),
                        None => usage(),
                    },
                    "--verdict" => match args.next().as_deref() {
                        Some("match") => {
                            filter.verdict = Some(strata_core::concepts::Verdict::Match)
                        }
                        Some("candidate") => {
                            filter.verdict = Some(strata_core::concepts::Verdict::Candidate)
                        }
                        Some("rejected") => {
                            filter.verdict = Some(strata_core::concepts::Verdict::Rejected)
                        }
                        _ => usage(),
                    },
                    "--kind" => match args.next() {
                        Some(v) => filter.entity_kind = Some(v),
                        None => usage(),
                    },
                    "--show-source" => show_source = true,
                    "--json" => json = true,
                    "--definitions" => match args.next() {
                        Some(p) => definition_paths.push(PathBuf::from(p)),
                        None => usage(),
                    },
                    _ => usage(),
                }
            }
            if let Some(cfg) = discover_config(Path::new(&path)) {
                definition_paths.extend(cfg.concept_definition_paths());
            }
            let definitions = match concepts::load_definitions(&definition_paths) {
                Ok(d) => d,
                Err(e) => {
                    return cli_error(
                        json,
                        "io_error",
                        ErrorClass::Internal,
                        format!("error loading concept definitions: {e}"),
                    );
                }
            };
            if engine_disabled_quiet(Path::new(&path), "concepts") {
                return ExitCode::SUCCESS;
            }
            match concepts::query_repository(Path::new(&path), &filter, &definitions) {
                Ok(results) => {
                    if json {
                        let values: Vec<serde_json::Value> = results
                            .iter()
                            .map(|r| {
                                serde_json::json!({
                                    "classification": r.classification,
                                    "location": r.location,
                                    "source": r.source,
                                })
                            })
                            .collect();
                        let doc = serde_json::json!({ "results": values });
                        let env = ResultEnvelope::new(
                            "query",
                            serde_json::json!({
                                "path": path,
                                "concept": filter.concept,
                                "verdict": filter.verdict,
                                "kind": filter.entity_kind,
                                "show_source": show_source,
                            }),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path(&path, None));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        concepts::print_query_results(&results, show_source);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error querying {}: {e}", path),
                ),
            }
        }
        Some("diff") => {
            let (Some(a), Some(b)) = (args.next(), args.next()) else {
                usage();
            };
            let mut json = false;
            let mut definition_paths: Vec<PathBuf> = Vec::new();
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--definitions" => match args.next() {
                        Some(p) => definition_paths.push(PathBuf::from(p)),
                        None => usage(),
                    },
                    _ => usage(),
                }
            }
            if engine_disabled_quiet(Path::new(&a), "diff")
                || engine_disabled_quiet(Path::new(&b), "diff")
            {
                return ExitCode::SUCCESS;
            }
            match diff::diff_directories_with_definitions(
                Path::new(&a),
                Path::new(&b),
                &definition_paths,
            ) {
                Ok(d) => {
                    if json {
                        let doc = serde_json::json!({
                            "from": a,
                            "to": b,
                            "diff": d,
                        });
                        let env = ResultEnvelope::new(
                            "diff",
                            serde_json::json!({"from": a, "to": b}),
                            doc,
                        )
                        .snapshot(SnapshotInfo::for_path(&format!("{a} -> {b}"), None));
                        println!("{}", env.to_json_string_pretty());
                    } else {
                        diff::print_diff(&d);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => cli_error(
                    json,
                    "analysis_failed",
                    ErrorClass::AnalysisFailed,
                    format!("error diffing {a} -> {b}: {e}"),
                ),
            }
        }
        Some("export") => {
            let Some(path) = args.next() else {
                usage();
            };
            if args.next().is_some() {
                usage();
            }
            match FactStore::open(Path::new(&path)) {
                Ok(store) => match facts::export_json(&store) {
                    Ok(json) => {
                        println!("{json}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => cli_error(
                        false,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error exporting facts: {e}"),
                    ),
                },
                Err(e) => cli_error(
                    false,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {path}: {e}"),
                ),
            }
        }
        Some("import") => {
            let (Some(db), Some(file)) = (args.next(), args.next()) else {
                usage();
            };
            if args.next().is_some() {
                usage();
            }
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    return cli_error(
                        false,
                        "io_error",
                        ErrorClass::Internal,
                        format!("error reading {file}: {e}"),
                    );
                }
            };
            match FactStore::open(Path::new(&db)) {
                Ok(store) => match facts::import_json(&store, &text) {
                    Ok(n) => {
                        println!("imported {n} facts into {db}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => cli_error(
                        false,
                        "store_error",
                        ErrorClass::Internal,
                        format!("error importing facts: {e}"),
                    ),
                },
                Err(e) => cli_error(
                    false,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                ),
            }
        }
        Some("search") => {
            let (Some(db), Some(query)) = (args.next(), args.next()) else {
                usage();
            };
            let mut limit = 20usize;
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--limit" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => limit = n,
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            match FactStore::open(Path::new(&db)) {
                Ok(store) => match store.search(&query, limit) {
                    Ok(hits) => {
                        if json {
                            let values: Vec<serde_json::Value> =
                                hits.iter().map(facts::exported_to_json).collect();
                            let doc = serde_json::json!({
                                "db": db,
                                "query": query,
                                "results": values,
                            });
                            let env = ResultEnvelope::new(
                                "search",
                                serde_json::json!({"db": db, "query": query, "limit": limit}),
                                doc,
                            )
                            .snapshot(SnapshotInfo::for_path(&db, None))
                            .page(PageInfo::bounded(Some(limit), hits.len()));
                            println!("{}", env.to_json_string_pretty());
                        } else {
                            println!("{} result(s) for \"{query}\"", hits.len());
                            for h in &hits {
                                let snippet: String = h
                                    .data
                                    .chars()
                                    .take(120)
                                    .collect::<String>()
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                println!(
                                    "  {:<24} {:<40} {}",
                                    h.fact_type, h.provenance.source, snippet
                                );
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => cli_error(
                        json,
                        "analysis_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error searching fact store {db}: {e}"),
                    ),
                },
                Err(e) => cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                ),
            }
        }
        Some("facts") => {
            let Some(db) = args.next() else {
                usage();
            };
            let mut query = FactQuery::default();
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--type" => match args.next() {
                        Some(v) => query.fact_type = Some(v),
                        None => usage(),
                    },
                    "--producer" => match args.next() {
                        Some(v) => query.producer = Some(v),
                        None => usage(),
                    },
                    "--function" => match args.next() {
                        Some(v) => query.function = Some(v),
                        None => usage(),
                    },
                    "--name" => match args.next() {
                        Some(v) => query.name = Some(v),
                        None => usage(),
                    },
                    "--concept" => match args.next() {
                        Some(v) => query.concept = Some(v),
                        None => usage(),
                    },
                    "--module" => match args.next() {
                        Some(v) => query.module = Some(v),
                        None => usage(),
                    },
                    "--ecosystem" => match args.next() {
                        Some(v) => query.ecosystem = Some(v),
                        None => usage(),
                    },
                    "--diag-kind" => match args.next() {
                        Some(v) => query.diag_kind = Some(v),
                        None => usage(),
                    },
                    "--source" => match args.next() {
                        Some(v) => query.source_prefix = Some(v),
                        None => usage(),
                    },
                    "--variant" => {
                        match args.next().and_then(|s| Variant::from_canonical_string(&s)) {
                            Some(v) => query.variant = Some(v),
                            None => {
                                eprintln!(
                                "error: --variant expects canonical variant JSON, e.g. '{{\"platform\":\"linux\"}}'"
                            );
                                return variant_arg_error(json);
                            }
                        }
                    }
                    "--limit" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => query.limit = Some(n),
                        None => usage(),
                    },
                    "--cursor" => match args.next().and_then(|s| s.parse::<i64>().ok()) {
                        Some(n) => query.after_id = Some(n),
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            match FactStore::open(Path::new(&db)) {
                Ok(store) => match store.query_page(&query) {
                    Ok((rows, cursor)) => {
                        if json {
                            let values: Vec<serde_json::Value> =
                                rows.iter().map(facts::exported_to_json).collect();
                            let doc = serde_json::json!({
                                "db": db,
                                "count": rows.len(),
                                "facts": values,
                            });
                            let env = ResultEnvelope::new(
                                "facts",
                                serde_json::json!({
                                    "db": db,
                                    "type": query.fact_type,
                                    "producer": query.producer,
                                    "function": query.function,
                                    "name": query.name,
                                    "concept": query.concept,
                                    "module": query.module,
                                    "ecosystem": query.ecosystem,
                                    "diag_kind": query.diag_kind,
                                    "source": query.source_prefix,
                                    "variant": query
                                        .variant
                                        .as_ref()
                                        .map(|v| v.to_canonical_string()),
                                    "limit": query.limit,
                                    "cursor": query.after_id,
                                }),
                                doc,
                            )
                            .snapshot(SnapshotInfo::for_path(&db, query.variant.as_ref()))
                            .page(PageInfo {
                                limit: query.limit,
                                returned: rows.len(),
                                truncated: query.limit.is_some_and(|l| rows.len() >= l),
                                cursor: cursor.map(|c| c.to_string()),
                            });
                            println!("{}", env.to_json_string_pretty());
                        } else {
                            println!("{} fact(s)", rows.len());
                            for r in &rows {
                                let snippet: String = r
                                    .data
                                    .chars()
                                    .take(100)
                                    .collect::<String>()
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                println!(
                                    "  {:<24} {:<40} {:<28} {}",
                                    r.fact_type,
                                    r.provenance.source,
                                    r.provenance.producer,
                                    snippet
                                );
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => cli_error(
                        json,
                        "analysis_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error querying fact store {db}: {e}"),
                    ),
                },
                Err(e) => cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                ),
            }
        }
        Some("diagnostics") => {
            let Some(db) = args.next() else {
                usage();
            };
            let mut query = FactQuery {
                fact_type: Some("diagnostic".to_string()),
                ..Default::default()
            };
            let mut json = false;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--kind" => match args.next() {
                        Some(v) => query.diag_kind = Some(v),
                        None => usage(),
                    },
                    "--producer" => match args.next() {
                        Some(v) => query.producer = Some(v),
                        None => usage(),
                    },
                    "--source" => match args.next() {
                        Some(v) => query.source_prefix = Some(v),
                        None => usage(),
                    },
                    "--variant" => {
                        match args.next().and_then(|s| Variant::from_canonical_string(&s)) {
                            Some(v) => query.variant = Some(v),
                            None => {
                                eprintln!(
                                "error: --variant expects canonical variant JSON, e.g. '{{\"platform\":\"linux\"}}'"
                            );
                                return variant_arg_error(json);
                            }
                        }
                    }
                    "--limit" => match args.next().and_then(|s| s.parse::<usize>().ok()) {
                        Some(n) => query.limit = Some(n),
                        None => usage(),
                    },
                    "--cursor" => match args.next().and_then(|s| s.parse::<i64>().ok()) {
                        Some(n) => query.after_id = Some(n),
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            match FactStore::open(Path::new(&db)) {
                Ok(store) => match diagnostics::collect(&store, &query) {
                    Ok(report) => {
                        if json {
                            let doc = diagnostics::payload(&report);
                            let env = ResultEnvelope::new(
                                "diagnostics",
                                serde_json::json!({
                                    "db": db,
                                    "kind": query.diag_kind,
                                    "producer": query.producer,
                                    "source": query.source_prefix,
                                    "variant": query
                                        .variant
                                        .as_ref()
                                        .map(|v| v.to_canonical_string()),
                                    "limit": query.limit,
                                    "cursor": query.after_id,
                                }),
                                doc,
                            )
                            .snapshot(SnapshotInfo::for_path(&db, query.variant.as_ref()))
                            .page(PageInfo {
                                limit: query.limit,
                                returned: report.diagnostics.len(),
                                truncated: query
                                    .limit
                                    .is_some_and(|l| report.diagnostics.len() >= l),
                                cursor: report.cursor.map(|c| c.to_string()),
                            });
                            if report.malformed > 0 {
                                eprintln!(
                                    "warning: {} diagnostic row(s) had unparseable payloads",
                                    report.malformed
                                );
                            }
                            println!("{}", env.to_json_string_pretty());
                        } else {
                            println!(
                                "{} diagnostic(s) across {} file(s)",
                                report.diagnostics.len(),
                                report.files
                            );
                            for d in &report.diagnostics {
                                println!("  {}", diagnostics::format_diagnostic(d));
                            }
                            if report.malformed > 0 {
                                eprintln!(
                                    "warning: {} diagnostic row(s) had unparseable payloads",
                                    report.malformed
                                );
                            }
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => cli_error(
                        json,
                        "analysis_failed",
                        ErrorClass::AnalysisFailed,
                        format!("error querying fact store {db}: {e}"),
                    ),
                },
                Err(e) => cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                ),
            }
        }
        Some("plugin") => {
            let Some(sub) = args.next() else {
                usage();
            };
            match sub.as_str() {
                "list" => {
                    let Some(dir) = args.next() else {
                        usage();
                    };
                    let mut json = false;
                    for arg in args.by_ref() {
                        match arg.as_str() {
                            "--json" => json = true,
                            _ => usage(),
                        }
                    }
                    match plugin::discover_plugins(Path::new(&dir)) {
                        Ok(entries) => {
                            if json {
                                let values: Vec<serde_json::Value> = entries
                                    .iter()
                                    .map(|e| match &e.manifest {
                                        Ok(m) => serde_json::json!({
                                            "dir": e.dir.display().to_string(),
                                            "manifest": m,
                                        }),
                                        Err(err) => serde_json::json!({
                                            "dir": e.dir.display().to_string(),
                                            "error": err,
                                        }),
                                    })
                                    .collect();
                                let doc = serde_json::json!({
                                    "dir": dir,
                                    "plugins": values,
                                });
                                let env = ResultEnvelope::new(
                                    "plugin list",
                                    serde_json::json!({"dir": dir}),
                                    doc,
                                )
                                .snapshot(SnapshotInfo::for_path(&dir, None));
                                println!("{}", env.to_json_string_pretty());
                                return ExitCode::SUCCESS;
                            }
                            if entries.is_empty() {
                                println!("no plugins found in {dir}");
                            }
                            for e in &entries {
                                match &e.manifest {
                                    Ok(m) => {
                                        println!(
                                            "{:<24} {:<8} protocol {}  {} -> {}",
                                            m.name,
                                            m.version,
                                            m.protocol,
                                            e.dir.display(),
                                            m.command.join(" ")
                                        );
                                        if let Some(d) = &m.description {
                                            println!("    {d}");
                                        }
                                        for (cmd, spec) in &m.commands {
                                            let mut line = format!("    command {cmd}");
                                            if let Some(d) = &spec.description {
                                                line.push_str(&format!(": {d}"));
                                            }
                                            if spec.input.is_some() {
                                                line.push_str(" [input schema]");
                                            }
                                            if spec.output.is_some() {
                                                line.push_str(" [output schema]");
                                            }
                                            println!("{line}");
                                        }
                                    }
                                    Err(err) => {
                                        println!("{}  INVALID: {}", e.dir.display(), err)
                                    }
                                }
                            }
                            ExitCode::SUCCESS
                        }
                        Err(e) => cli_error(
                            json,
                            "analysis_failed",
                            ErrorClass::AnalysisFailed,
                            format!("error scanning {dir}: {e}"),
                        ),
                    }
                }
                "run" => {
                    let (Some(dir), Some(command)) = (args.next(), args.next()) else {
                        usage();
                    };
                    let mut input = serde_json::json!({});
                    let mut timeout = plugin::DEFAULT_TIMEOUT;
                    let mut db_path: Option<String> = None;
                    while let Some(flag) = args.next() {
                        match flag.as_str() {
                            "--input" => {
                                let Some(file) = args.next() else {
                                    usage();
                                };
                                let text = match std::fs::read_to_string(&file) {
                                    Ok(t) => t,
                                    Err(e) => {
                                        return cli_error(
                                            false,
                                            "io_error",
                                            ErrorClass::Internal,
                                            format!("error reading {file}: {e}"),
                                        );
                                    }
                                };
                                match serde_json::from_str(&text) {
                                    Ok(v) => input = v,
                                    Err(e) => {
                                        return cli_error(
                                            false,
                                            "parse_failed",
                                            ErrorClass::AnalysisFailed,
                                            format!("error parsing {file} as JSON: {e}"),
                                        );
                                    }
                                }
                            }
                            "--db" => {
                                let Some(p) = args.next() else {
                                    usage();
                                };
                                db_path = Some(p);
                            }
                            "--timeout" => {
                                let Some(secs) = args.next() else {
                                    usage();
                                };
                                match secs.parse::<u64>() {
                                    Ok(s) => timeout = std::time::Duration::from_secs(s),
                                    Err(_) => {
                                        return cli_error(
                                            false,
                                            "usage",
                                            ErrorClass::Usage,
                                            "error: --timeout expects integer seconds",
                                        );
                                    }
                                }
                            }
                            _ => usage(),
                        }
                    }
                    let manifest_path = Path::new(&dir).join(plugin::MANIFEST_FILE);
                    let manifest = match plugin::parse_manifest(&manifest_path) {
                        Ok(m) => m,
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::FAILURE;
                        }
                    };
                    let context = plugin::PluginContext {
                        project_root: std::env::current_dir()
                            .ok()
                            .map(|p| p.display().to_string()),
                        entity: None,
                        variant: serde_json::to_value(configured_variant(Path::new("."))).ok(),
                        analysis_profile: None,
                        supported_payloads: plugin::SUPPORTED_PAYLOADS
                            .iter()
                            .map(|s| s.to_string())
                            .collect(),
                        trust_level: Some(manifest.trust),
                    };
                    let req = plugin::request_with_context(&command, &input, context);
                    match plugin::run_plugin(&manifest, Path::new(&dir), &req, timeout) {
                        Ok(output) => {
                            if let Some(db) = &db_path {
                                match FactStore::open(Path::new(db)) {
                                    Ok(store) => {
                                        let trust = serde_json::to_value(manifest.trust)
                                            .ok()
                                            .and_then(|v| v.as_str().map(str::to_string))
                                            .unwrap_or_default();
                                        match facts::import_plugin_facts(
                                            &store,
                                            &manifest.name,
                                            &manifest.version,
                                            &trust,
                                            &output,
                                        ) {
                                            Ok(n) => {
                                                eprintln!("stored {n} plugin fact(s) into {db}")
                                            }
                                            Err(e) => {
                                                return cli_error(
                                                    false,
                                                    "store_error",
                                                    ErrorClass::Internal,
                                                    format!(
                                                        "error storing plugin facts into {db}: {e}"
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        return cli_error(
                                            false,
                                            "store_error",
                                            ErrorClass::Internal,
                                            format!("error opening fact store {db}: {e}"),
                                        );
                                    }
                                }
                            }
                            let env = ResultEnvelope::new(
                                "plugin run",
                                serde_json::json!({"dir": dir, "command": command}),
                                output,
                            )
                            .snapshot(SnapshotInfo::for_path(&dir, None));
                            println!("{}", env.to_json_string_pretty());
                            ExitCode::SUCCESS
                        }
                        Err(e) => cli_error(
                            false,
                            "internal_error",
                            ErrorClass::Internal,
                            format!("plugin '{command}' failed: {e}"),
                        ),
                    }
                }
                _ => usage(),
            }
        }
        Some("summaries") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let path = Path::new(&path);
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                return cli_error(
                    json,
                    "usage",
                    ErrorClass::Usage,
                    "error: summaries supports .rs crate roots only",
                );
            }
            summaries::run(path, json)
        }
        Some("corpus") => {
            let mut positional = Vec::new();
            let mut json = false;
            let mut strict = false;
            let mut run_mode = false;
            let mut checkout_dir: Option<PathBuf> = None;
            let mut only: Vec<String> = Vec::new();
            let mut baselines_dir: Option<PathBuf> = None;
            let mut with_callgraph = false;
            let mut with_dataflow = false;
            let args_vec: Vec<String> = args.by_ref().collect();
            let mut args_vec = args_vec;
            // `strata corpus run <manifest>` selects the runner; flags
            // may appear in any order.
            if args_vec.first().map(String::as_str) == Some("run") {
                run_mode = true;
                args_vec.remove(0);
            }
            let mut i = 0;
            while i < args_vec.len() {
                match args_vec[i].as_str() {
                    "--json" => json = true,
                    "--strict" => strict = true,
                    "--with-callgraph" => with_callgraph = true,
                    "--with-dataflow" => with_dataflow = true,
                    "--checkout-dir" => {
                        i += 1;
                        match args_vec.get(i) {
                            Some(d) => checkout_dir = Some(PathBuf::from(d)),
                            None => usage(),
                        }
                    }
                    "--only" => {
                        i += 1;
                        match args_vec.get(i) {
                            Some(n) => only.push(n.clone()),
                            None => usage(),
                        }
                    }
                    "--baselines" => {
                        i += 1;
                        match args_vec.get(i) {
                            Some(d) => baselines_dir = Some(PathBuf::from(d)),
                            None => usage(),
                        }
                    }
                    _ => positional.push(args_vec[i].clone()),
                }
                i += 1;
            }
            if positional.len() != 1 {
                usage();
            }
            let path = Path::new(&positional[0]);
            if run_mode {
                let opts = corpus::RunOptions {
                    checkout_dir,
                    only,
                    with_callgraph,
                    with_dataflow,
                    baselines_dir,
                };
                let report = match corpus::run(path, &opts) {
                    Ok(r) => r,
                    Err(e) => {
                        return cli_error(
                            json,
                            "internal_error",
                            ErrorClass::Internal,
                            format!("error: {e}"),
                        );
                    }
                };
                let errors = report
                    .entries
                    .iter()
                    .filter(|e| e.status == "error")
                    .count();
                if json {
                    let env = ResultEnvelope::new(
                        "corpus run",
                        serde_json::json!({
                            "manifest": path.display().to_string(),
                            "with_callgraph": with_callgraph,
                            "with_dataflow": with_dataflow,
                        }),
                        serde_json::to_value(&report).unwrap_or_default(),
                    )
                    .snapshot(SnapshotInfo::for_path(&path.display().to_string(), None))
                    .status(if errors > 0 {
                        ResultStatus::Partial
                    } else {
                        ResultStatus::Ok
                    });
                    println!("{}", env.to_json_string_pretty());
                } else {
                    println!(
                        "corpus run: {} entries, checkout dir {}",
                        report.entries.len(),
                        report.checkout_dir
                    );
                    for e in &report.entries {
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
                                    .map(|c| {
                                        format!(" edges={}/{} resolved", c.resolved_edges, c.edges)
                                    })
                                    .unwrap_or_default();
                                let df = m
                                    .dataflow
                                    .as_ref()
                                    .map(|d| format!(" dfacts={}", d.facts_total))
                                    .unwrap_or_default();
                                println!(
                                    "  {:<18} {:<7} {:<5} files={} [{}] symbols={} calls={} parse_err={}/{} runtime={}ms{}{}",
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
                                );
                            }
                            None => {
                                println!(
                                    "  {:<18} {:<7} {:<5} error: {}",
                                    e.project,
                                    e.status,
                                    e.checkout,
                                    e.error.as_deref().unwrap_or("unknown")
                                );
                            }
                        }
                    }
                    if errors > 0 {
                        println!(
                            "{errors} entr{} failed",
                            if errors == 1 { "y" } else { "ies" }
                        );
                    }
                }
                return if errors > 0 {
                    ExitCode::FAILURE
                } else {
                    ExitCode::SUCCESS
                };
            }
            let (manifest, problems) = match corpus::load_manifest(path) {
                Ok(v) => v,
                Err(e) => {
                    return cli_error(
                        json,
                        "internal_error",
                        ErrorClass::Internal,
                        format!("error: {e}"),
                    );
                }
            };
            if json {
                let out = serde_json::json!({
                    "manifest": manifest,
                    "problems": problems,
                });
                let env = ResultEnvelope::new(
                    "corpus",
                    serde_json::json!({"manifest": path.display().to_string()}),
                    out,
                )
                .snapshot(SnapshotInfo::for_path(&path.display().to_string(), None))
                .status(if problems.is_empty() {
                    ResultStatus::Ok
                } else {
                    ResultStatus::Partial
                });
                println!("{}", env.to_json_string_pretty());
            } else {
                println!(
                    "corpus manifest {} (schema v{})",
                    path.display(),
                    manifest.version
                );
                for e in &manifest.entries {
                    let state = if e.enabled { "enabled" } else { "candidate" };
                    println!(
                        "  {:<20} {:<10} {}",
                        e.project,
                        state,
                        corpus::entry_source(e)
                    );
                    println!(
                        "      languages={:?} build={:?} caps={}",
                        e.languages,
                        e.build_systems,
                        e.expected_capabilities.len()
                    );
                }
                if problems.is_empty() {
                    println!(
                        "{} entries ({} enabled), no problems",
                        manifest.entries.len(),
                        manifest.enabled().count()
                    );
                } else {
                    for p in &problems {
                        eprintln!("problem: {p}");
                    }
                    println!(
                        "{} entries ({} enabled), {} problem(s)",
                        manifest.entries.len(),
                        manifest.enabled().count(),
                        problems.len()
                    );
                }
            }
            if strict && !problems.is_empty() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Some("analyze") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut db_path: Option<String> = None;
            let mut json = false;
            let mut definition_paths: Vec<PathBuf> = Vec::new();
            let mut variant = configured_variant(Path::new(&path));
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--db" => match args.next() {
                        Some(p) => db_path = Some(p),
                        None => usage(),
                    },
                    "--variant" => match parse_variant_arg(args.next()) {
                        Ok(v) => variant = v,
                        Err(()) => return variant_arg_error(json),
                    },
                    "--definitions" => match args.next() {
                        Some(p) => definition_paths.push(PathBuf::from(p)),
                        None => usage(),
                    },
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            let root = Path::new(&path);
            let cfg = discover_config(root);
            // Default store: <root>/.strata/facts.db (created on demand).
            let (db, created_default) = match &db_path {
                Some(p) => (p.clone(), false),
                None => (
                    root.join(".strata").join("facts.db").display().to_string(),
                    true,
                ),
            };
            if created_default {
                if let Some(parent) = Path::new(&db).parent() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            match FactStore::open(Path::new(&db)) {
                Ok(store) => {
                    match analyze::run(root, &store, &variant, &definition_paths, cfg.as_ref()) {
                        Ok(summary) => {
                            if json {
                                let doc = serde_json::json!({
                                    "root": path,
                                    "db": db,
                                    "files": summary.files,
                                    "entities": summary.entities,
                                    "symbols": summary.symbols,
                                    "imports": summary.imports,
                                    "call_sites": summary.call_sites,
                                    "classifications": summary.classifications,
                                    "language_versions": summary.language_versions,
                                    "dependency_versions": summary.dependency_versions,
                                });
                                let env = ResultEnvelope::new(
                                    "analyze",
                                    serde_json::json!({"root": path, "db": db}),
                                    doc,
                                )
                                .snapshot(SnapshotInfo::for_path_with_config(
                                    &path,
                                    Some(&variant),
                                    cfg.as_ref(),
                                ))
                                .limitations(analyze::ANALYZE_LIMITATIONS.iter().copied());
                                println!("{}", env.to_json_string_pretty());
                            } else {
                                println!("analyzed {} ({} files)", path, summary.files);
                                println!("  entities:      {}", summary.entities);
                                println!("  symbols:       {}", summary.symbols);
                                println!("  imports:       {}", summary.imports);
                                println!("  call sites:    {}", summary.call_sites);
                                println!("  classifications: {}", summary.classifications);
                                println!("  language versions: {}", summary.language_versions);
                                println!("  dependency versions: {}", summary.dependency_versions);
                                println!("facts stored in {db}");
                                for l in analyze::ANALYZE_LIMITATIONS {
                                    eprintln!("note: {l}");
                                }
                            }
                            ExitCode::SUCCESS
                        }
                        Err(e) => cli_error(
                            json,
                            "analysis_failed",
                            ErrorClass::AnalysisFailed,
                            format!("error analyzing {path}: {e}"),
                        ),
                    }
                }
                Err(e) => cli_error(
                    json,
                    "store_error",
                    ErrorClass::Internal,
                    format!("error opening fact store {db}: {e}"),
                ),
            }
        }
        Some("passes") => {
            let mut json = false;
            for arg in args.by_ref() {
                match arg.as_str() {
                    "--json" => json = true,
                    _ => usage(),
                }
            }
            if json {
                let env = ResultEnvelope::new(
                    "passes",
                    serde_json::json!({}),
                    serde_json::to_value(strata_core::passes::PASSES).unwrap_or_default(),
                );
                println!("{}", env.to_json_string_pretty());
            } else {
                println!("{} analysis passes", strata_core::passes::PASSES.len());
                for p in strata_core::passes::PASSES {
                    println!(
                        "  {:<36} v{}  scope={:?} precision={:?} outputs={}",
                        p.name,
                        p.version,
                        p.scope,
                        p.precision,
                        if p.outputs.is_empty() {
                            "(report)".to_string()
                        } else {
                            p.outputs.join(",")
                        }
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Some("version") => {
            println!("strata {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_format_args;

    fn norm(args: &[&str]) -> Vec<String> {
        normalize_format_args(args.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn format_json_becomes_json_flag() {
        assert_eq!(norm(&["--format", "json"]), vec!["--json"]);
        assert_eq!(norm(&["--format=json"]), vec!["--json"]);
    }

    #[test]
    fn format_text_emits_nothing() {
        assert_eq!(norm(&["--format", "text"]), Vec::<String>::new());
        assert_eq!(norm(&["--format=text"]), Vec::<String>::new());
    }

    #[test]
    fn format_preserves_positionals_and_other_flags() {
        assert_eq!(
            norm(&["src", "--format", "json", "--limit", "5"]),
            vec!["src", "--json", "--limit", "5"]
        );
    }

    #[test]
    fn invalid_format_values_pass_through_for_usage_error() {
        assert_eq!(norm(&["--format", "xml"]), vec!["--format", "xml"]);
        assert_eq!(norm(&["--format"]), vec!["--format"]);
        assert_eq!(norm(&["--format=xml"]), vec!["--format=xml"]);
    }
}
