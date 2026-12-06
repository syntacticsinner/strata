use std::env;
use std::path::Path;
use std::process::ExitCode;

use strata_core::scan;

fn usage() -> ! {
    eprintln!("usage: strata <command> [args]");
    eprintln!();
    eprintln!("commands:");
    eprintln!("  scan <path>   scan a repository and print a file inventory");
    eprintln!("  version       print the version");
    std::process::exit(2);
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
        Some("version") => {
            println!("strata {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
