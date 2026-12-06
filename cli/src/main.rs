use std::collections::BTreeMap;
use std::env;
use std::path::Path;
use std::process::ExitCode;

use strata_core::{build, scan};
use strata_frontends::model::{Symbol, SymbolKind};
use strata_frontends::{python::PythonFile, rust::RustFile};

fn usage() -> ! {
    eprintln!("usage: strata <command> [args]");
    eprintln!();
    eprintln!("commands:");
    eprintln!("  scan <path>              scan a repository and print a file inventory");
    eprintln!("  build <makefile> [--set K=V]...");
    eprintln!("                           parse a Makefile and print the build model");
    eprintln!("  generated <makefile>     parse a Makefile and print generated artifacts");
    eprintln!("  symbols <file.rs>       parse a Rust file and print its symbols");
    eprintln!("  version                  print the version");
    std::process::exit(2);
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
    println!(
        "  {:<7} {:<24} {}:{}-{}:{}",
        kind,
        sym.name,
        sym.range.start_row + 1,
        sym.range.start_col,
        sym.range.end_row + 1,
        sym.range.end_col
    );
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("scan") => {
            let Some(path) = args.next() else {
                usage();
            };
            match scan::scan_repository(Path::new(&path)) {
                Ok(repo) => {
                    println!("scanned {}", repo.root.display());
                    println!("{} files", repo.files.len());
                    let mut counts = repo.language_counts();
                    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
                    for (lang, n) in counts {
                        println!("  {:<20} {}", lang.name(), n);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error scanning {}: {e}", path);
                    ExitCode::FAILURE
                }
            }
        }
        Some("build") => {
            let Some(path) = args.next() else {
                usage();
            };
            let mut overrides = BTreeMap::new();
            let mut rest = args.peekable();
            while let Some(arg) = rest.next() {
                if arg == "--set" {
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
            match build::parse_makefile(Path::new(&path)) {
                Ok(model) => {
                    println!("makefile {}", model.makefile.display());
                    println!(
                        "{} variables, {} targets",
                        model.variables.len(),
                        model.targets.len()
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
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error parsing {}: {e}", path);
                    ExitCode::FAILURE
                }
            }
        }
        Some("generated") => {
            let Some(path) = args.next() else {
                usage();
            };
            match build::parse_makefile(Path::new(&path)) {
                Ok(model) => {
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
                Err(e) => {
                    eprintln!("error parsing {}: {e}", path);
                    ExitCode::FAILURE
                }
            }
        }
        Some("symbols") => {
            let Some(path) = args.next() else {
                usage();
            };
            let path = Path::new(&path);
            let is_python = path.extension().and_then(|e| e.to_str()) == Some("py");
            let result = if is_python {
                PythonFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
            } else {
                RustFile::parse(path).map(|f| (f.has_error(), f.symbols(), f.comments()))
            };
            match result {
                Ok((has_error, symbols, _comments)) => {
                    if has_error {
                        eprintln!("warning: {} contains syntax errors", path.display());
                    }
                    for sym in symbols {
                        print_symbol(&sym);
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error reading {}: {e}", path.display());
                    ExitCode::FAILURE
                }
            }
        }
        Some("version") => {
            println!("strata {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
