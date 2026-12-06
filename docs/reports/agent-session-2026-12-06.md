# Agent Session Report — 2026-12-06 (Phase 2 kickoff)

Autonomous session started via [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md). Three increments landed on `main`; session stopped at a coherent boundary with context remaining for follow-up work.

## What was done

### PR #14 — Rust call graph + concept evidence (`224a5f7`)

- `frontends::rust::RustFile::call_sites` — per-function call expressions (`name()`, `a::b::name()`, `recv.name()`); closures attributed to the enclosing function; macro invocations excluded
- `frontends::callgraph` — `RustProject::call_graph` resolves callees via same-file functions, `use` imports, `crate::`/`self::`/`super::` paths, `Type::method`, `self.method`; unresolved sites recorded honestly
- `strata calls <crate-root.rs> [--db] [--callers-of NAME]`; `call_edge` facts
- `EntityProfile.calls`/`called_by` + `Predicate::Calls`/`CalledBy`; `data-transformer` bumped to v2 with a `Calls` supporting predicate (fixture verdicts unchanged)
- Fixture `lib.rs` (both revisions): hoisted `format_name` call out of `format!` so the sample project exercises a resolved cross-file edge (body-only; semantic diff unaffected)
- Completes the call half of roadmap 1.6

### PR #15 — Liveness analysis (`b303c0a`)

- `core::dataflow::liveness` — backward may-analysis, per-block `live_in`/`live_out`
- `strata dataflow --analysis liveness`; `liveness` fact type; `--analysis` flag added (default unchanged)
- First increment of roadmap 2.2

### PR #16 — Cargo.toml build model (`13b37f8`)

- `core::cargo::parse_cargo_toml` — package metadata, workspace members, targets (explicit + auto-discovery with `auto*` flags, snake_cased lib names, dedup), dependencies (normal/dev/build, `target.'cfg()'` tables, registry/path/git/workspace, optional, features), `[features]`
- `strata cargo <manifest>`; `toml` 0.9.12 dep in strata-core; `tests/fixtures/cargo-sample/`
- First increment of roadmap 2.4

## Verification

- `cargo test --workspace`: all green (94+ tests after all PRs)
- `cargo clippy --workspace --all-targets -- -D warnings`: clean
- `cargo fmt --check`: clean
- CI green on all three PRs; all squash-merged

## What remains / suggested next increments

- **2.1:** Python call sites / deeper Rust or Python semantics (Tier 3+ types); `CalledBy` predicate is implemented but unused by the builtin concept
- **2.2:** more analyses (available expressions, use-def chains beyond reaching definitions, dead-store detection consumer of liveness)
- **2.3:** storage improvements (graph indexes, content-addressed caching, incremental invalidation)
- **2.4:** CMake or deeper Cargo semantics (patches, profiles, workspace inheritance, `required-features`)
- **2.5/2.6:** plugin system, CLI export/import
- Concept definitions are still in-code, not versioned data files

## Known limitations introduced

- Call graph: syntax-directed only; macros, glob imports, `use as` aliases, non-`self` receivers unresolved; enum-variant constructors appear as unresolved calls
- Rust CFG `uses_of` counts enum-variant constructor identifiers (e.g. `Some`, `Ok`) as variable uses — visible in liveness output; pre-existing behavior, worth a frontend fix later
- Cargo parser ignores `[patch]`/`[replace]`, profiles, workspace inheritance, `required-features`, and build-script semantics
