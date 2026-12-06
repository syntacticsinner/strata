# Session report: `[analysis] enabled`, Cargo/CMake build-model depth, VCS ignore sources, config diff

**Date:** 2026-12-06
**Scope:** Autonomous kickoff session (`docs/development/agent-kickoff-prompt.md`), Phase 2 roadmap items 2.4 (build systems), 2.6 (CLI/tooling config remainder)
**Branch:** `feature/analysis-enabled-and-cargo-workspace` — 10 commits, one PR

## What was done

### `[analysis] enabled` engine selection (2.6)

- `core::config`: new `[analysis] enabled` array — a whitelist of engine
  names (`versions`, `dataflow`, `callgraph`, `concepts`, `diff`,
  `build-model`, plus `dataflow.<analysis>` for each of the five
  analyses via new `core::dataflow::ANALYSES`). `ProjectConfig::
  engine_enabled` implements family/qualified semantics; unknown
  entries warn, type errors are hard errors.
- `cli`: `engine_disabled`/`engine_disabled_quiet` helpers gate
  `versions`, `dataflow` (per-analysis), `calls`, `concepts`, `query`,
  `diff` (either revision's config), and `build`/`cargo`/`cmake`/
  `generated` (`build-model`). Disabled engines print a notice to
  stderr and exit successfully. `strata config` prints the list.
- `query`/`diff` use the quiet variant to avoid double-printing config
  warnings (their callees discover config themselves).

### Cargo manifest depth (2.4)

- `package.edition`/`rust-version` literal parsing plus
  `{ workspace = true }` inheritance; then generalized: any
  string-valued `package.<field> = { workspace = true }` resolves into
  `CargoModel::package_inherited` (license, repository, description, ...;
  non-string values unmodeled). `strata cargo` prints all of these.
- `[patch.<registry>]` tables parsed into `CargoModel::patches`
  (registry, crate, resolved `DepSource`), printed by `strata cargo`.
- `[profile.<name>]` scalar settings into `CargoModel::profiles`
  (per-package override tables skipped).
- `[workspace] exclude` parsed; `members` globs verified against the
  filesystem via a small component-wise glob engine (`*`, `?`, `[...]`,
  `**`; hidden dirs skipped, `..` rejected) into
  `workspace_member_dirs` (dirs containing `Cargo.toml`) and
  `workspace_unmatched_members`. `strata cargo` prints resolved members
  and unmatched warnings.

### CMake depth (2.4)

- `CMakeModel` records `include()`/`add_subdirectory()` references
  (`${VAR}`-expanded) — first increment recorded them only.
- `parse_cmake` now follows resolvable references recursively:
  `include()` targets existing relative to the including file, and
  `add_subdirectory()` dirs containing `CMakeLists.txt`. Commands are
  processed file-by-file so `set()` ordering is preserved; each file
  runs at most once (canonical-path cycle guard). Unresolvable
  references (e.g. `find_package` modules) are recorded but not
  followed. Directory scopes are not modeled — subdirectory contents
  merge into the parent namespace (documented over-approximation).
- `parse_cmake_str` kept for tests; it records references without
  following (no filesystem context).

### Scanner: VCS ignore sources (2.6)

- The ignore chain is now seeded with git's global `core.excludesFile`
  (`Gitignore::global`) and the enclosing repo's `.git/info/exclude`
  (patterns relative to the worktree root; `commondir` followed for
  linked worktrees; `.git` file/gitdir resolution for worktrees and
  submodules). Both sit below every `.gitignore` in precedence, matching
  git. Other ignore files above the scan root remain unconsulted.

### Config diff reporting (2.6)

- `SemanticSnapshot` gains `config: Option<ConfigRecord>` (path,
  FNV-1a fingerprint, canonical serialization of modeled fields).
  `diff_snapshots` emits `project-config` added/removed/modified
  changes; modified details name differing modeled fields, or note
  "modeled fields unchanged" for formatting/comment-only edits.
  `strata diff` captures the record via `ConfigRecord::capture`.

## Verification

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — clean.
- New tests: config engine gating (5), Cargo inheritance/patches/
  profiles/members/glob (6), CMake follow/cycle/missing (3), scan
  info-exclude + precedence (2), diff config changes (2).
- Manual smoke: `strata dataflow`/`calls`/`config` on a temp project
  with `[analysis] enabled` verified gating and printing.

## What remains / next candidates

- 2.6 config remainder: user-global config (`~/.config/strata/`),
  per-directory nested configs.
- 2.4 Cargo remainder: `package.workspace` rename keys, non-string
  inherited `[workspace.package]` fields, per-package profile
  overrides, patch application to the dep graph.
- 2.4 CMake remainder: conditionals, generator expressions,
  directory-scope isolation, `CMAKE_MODULE_PATH` lookup.
- 2.2 analysis gaps: finer liveness/dead-store granularity,
  expression-level available expressions, abstract interpretation,
  CFG subset gaps.
- 2.1 frontend depth: type information, variable identity beyond
  names.
- 2.7: build-configuration → `Variant` derivation.

## Notes for the next agent

- `engine_disabled_quiet` exists because `concepts`/`query`/`diff`
  callees run their own `ProjectConfig::discover` (which prints
  warnings); don't re-add `discover_config` there or warnings
  double-print. `concepts` still uses `discover_config` for provenance
  (`cfg.as_ref()` in `store_classifications`).
- The Cargo glob engine (`glob_component_match`, `glob_path_match`,
  `descend_members`) is local to `core::cargo`; reuse or extract if
  another subsystem needs glob matching.
- CMake `include()`/`add_subdirectory()` are followed only when the
  expanded arg resolves to a file relative to the *including* file's
  directory; `CMAKE_MODULE_PATH` and `include()` module names are not
  searched.
- Global gitignore honoring means scans are environment-dependent
  (a user's `core.excludesFile` applies); tests avoid relying on its
  contents.
