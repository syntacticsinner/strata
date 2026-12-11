---
name: verify
description: Run Strata's CI-equivalent verification suite (cargo build, test, clippy -D warnings, fmt --check). Use when asked to verify, check, build, test, lint, or before committing or opening a PR.
argument-hint: "[package]"
allowed-tools:
  - exec
  - read
permissions:
  allow:
    - Exec(cargo build)
    - Exec(cargo test)
    - Exec(cargo clippy)
    - Exec(cargo fmt)
    - Exec(cargo check)
---

Run the CI verification suite for the Strata workspace and report the outcome.

The canonical commands (see `CONTRIBUTING.md`, `docs/development/testing.md`,
and `.github/workflows/ci.yml`) are:

1. `cargo build --workspace --all-targets`
2. `cargo test --workspace`
3. `cargo clippy --workspace --all-targets -- -D warnings`
4. `cargo fmt --all -- --check`

If the user passed a package name as an argument, scope `cargo test` and
`cargo clippy` to that package (`-p <name>`) but still run the workspace-wide
build and fmt check.

Rules:

- Run the commands in order; stop and report at the first failure — do not
  attempt fixes unless the user asked you to.
- If `cargo fmt --check` fails, report the offending files; do NOT run
  `cargo fmt` to auto-fix unless asked.
- Keep output manageable: use quiet flags where available and summarize
  failures rather than pasting full logs.
- When done, state clearly: PASS or FAIL, which step failed, and the
  first actionable error.
