//! `strata corpus mutate`: planted-defect generation for the eval
//! harness (capability X36 mutate slice —
//! `docs/decisions/corpus-mutation.md`).
//!
//! Delegates to `core::mutate::mutate_path`: mutants plus a generated
//! `expect.toml` under `--out`, scored by `strata eval`.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use strata_core::error::ErrorClass;
use strata_core::result::ResultEnvelope;

use crate::cli_error;

/// Parsed `strata corpus mutate` options.
#[derive(Debug, Default)]
pub struct MutateOptions {
    /// Output directory for mutants + `expect.toml`; defaults to
    /// `<input>.mutants`.
    pub out: Option<PathBuf>,
    /// Operator ids to apply (`dead-store`, ...); `None` = all
    /// applicable.
    pub operators: Option<Vec<String>>,
    /// Emit the `strata-result/1` envelope instead of text.
    pub json: bool,
}

/// Run `strata corpus mutate <path>`.
pub fn run(path: &str, opts: &MutateOptions, out: &mut dyn Write) -> ExitCode {
    if let Some(ids) = &opts.operators {
        let unknown: Vec<&str> = ids
            .iter()
            .filter(|id| strata_core::mutate::operator_by_id(id).is_none())
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            let valid = strata_core::mutate::OPERATORS
                .iter()
                .map(|op| op.id)
                .collect::<Vec<_>>()
                .join(", ");
            return cli_error(
                opts.json,
                "usage_error",
                ErrorClass::Usage,
                format!(
                    "unknown operator(s) {} — valid: {valid}",
                    unknown.join(", ")
                ),
            );
        }
    }
    let input = PathBuf::from(path);
    let out_dir = opts.out.clone().unwrap_or_else(|| {
        let mut p = input.clone().into_os_string();
        p.push(".mutants");
        PathBuf::from(p)
    });
    let report = match strata_core::mutate::mutate_path(&input, &out_dir, opts.operators.as_deref())
    {
        Ok(r) => r,
        Err(e) => {
            return cli_error(opts.json, "mutate_error", ErrorClass::Usage, e);
        }
    };

    let request = serde_json::json!({
        "input": path,
        "out": out_dir,
        "operators": opts.operators,
    });
    if opts.json {
        let env = ResultEnvelope::new(
            "corpus mutate",
            request,
            serde_json::json!({
                "mutants": report.mutants,
                "skipped": report.skipped,
                "manifest": report.manifest,
                "out_dir": report.out_dir,
            }),
        );
        let _ = writeln!(out, "{}", env.to_json_string_pretty());
    } else {
        let _ = writeln!(
            out,
            "generated {} mutant(s) under {}",
            report.mutants.len(),
            report.out_dir.display()
        );
        for m in &report.mutants {
            let _ = writeln!(
                out,
                "  {:<22} {:<28} {:<22} contains {:?}",
                m.operator, m.file, m.analysis, m.contains
            );
        }
        for s in &report.skipped {
            let _ = writeln!(out, "  skipped {} ({})", s.file, s.reason);
        }
        let _ = writeln!(
            out,
            "\nexpectations written to {} — score with `strata eval {}`",
            report.manifest.display(),
            report.manifest.display()
        );
    }
    ExitCode::SUCCESS
}
