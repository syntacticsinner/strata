# Decision: Per-Project Configuration File (`strata.toml`)

**Status:** Accepted
**Date:** 2026-12-06

## Context and forces

Strata analyzes arbitrary repositories it does not control. Some analysis
inputs cannot be inferred: project-specific exclusions (vendored trees,
fixture directories), default analysis configuration (a default `Variant`),
and — later — analysis/concept selection. The scanner previously had only a
hardcoded `SKIP_DIRS` list. The research note
[`../research/per-project-config-files.md`](../research/per-project-config-files.md)
surveyed how comparable tools (ripgrep ignore files, Semgrepignore, CodeQL,
clangd, EditorConfig, ctags, SonarQube, pre-commit) solve this and recommended
a shape. This decision adopts that recommendation for the first
configuration-management increment (roadmap 2.6).

Forces:

- The analyzed repository is untrusted input; config must be parsed
  defensively and must never trigger code execution or writes.
- Config content is an analysis input: it must be recorded in fact
  provenance and participate in cache keys (anticipated by
  `storage-and-query.md`), and config changes should surface in diffs.
- Config must not shadow build-system truth (dependency lists, feature
  flags already declared in Cargo.toml/CMakeLists.txt) — the CodeQL
  `paths-ignore`-under-build-tracing lesson.
- The `toml` crate is already a dependency; TOML is stricter than YAML and
  nests well.

## Decision

Define an optional `strata.toml` project configuration file:

- **Discovery:** the nearest ancestor directory of the scan target
  containing `strata.toml` wins. The upward search stops after checking a
  directory containing a VCS marker (`.git` file or directory, `.hg`,
  `.svn`), so configs above the repository root are never picked up.
  `start` may be a file (its parent is used) or a directory.
- **Format:** TOML, `schema_version` (currently only `1`; newer versions
  are a hard error, per the pre-commit `minimum_pre_commit_version`
  precedent). v1 keys:
  - `root = true` — accepted boundary marker; with nearest-wins discovery
    it currently has no additional effect (reserved for future layered
    discovery).
  - `[scan] extra_excludes` — array of gitignore-syntax patterns,
    additive only, compiled with the `ignore` crate's `Gitignore` rooted
    at the config directory. `!` negation and directory-only patterns
    work; like git, files under an excluded directory cannot be
    re-included because excluded directories are not descended into.
  - `[analysis] default_variant` — a table (`platform`, `build_type`,
    `features`, `versions`) parsed into `core::variant::Variant`. Used as
    the fact-tagging variant for `versions`, `dataflow`, `calls`, and
    `concepts` when `--variant` is not passed; `--variant` overrides it.
- **Robustness:** unknown keys at every level produce warnings, not
  errors (forward compatibility). Type errors on known keys are errors.
- **Precedence:** CLI flags > project `strata.toml` > (future)
  user-global defaults. Project-committed config is authoritative for
  correctness — the clangd user-over-project inversion is rejected
  because Strata's output feeds provenance and diffing, not personal
  editing preferences.
- **Provenance:** the config path and a stable FNV-1a 64-bit content
  fingerprint (`ProjectConfig::provenance_assumption`) are recorded in
  fact provenance assumptions for all CLI fact producers
  (`concept_classification`, `call_edge`, `language_version`, and the
  four data-flow fact types).
- **CLI:** `strata scan` and the profile-building commands
  (`concepts`, `query`, `diff`) apply `extra_excludes` automatically;
  `strata config <dir>` prints the discovered config.

Explicitly out of scope for v1 (reserved, warn-if-unknown today):
`include_generated`/`generated_dirs` tagging, `[analysis] enabled` engine
selection, user-global config (`~/.config/strata/`), per-directory nested
configs, and config-defined concepts/plugins.

## Alternatives considered

### Alternative 1: `.strata/config.toml` directory

A directory future-proofs for per-concern files (`config.toml`,
`concepts/`, ignore files). Rejected for now: a single file covers the v1
schema, and a directory can be added later without breaking the file
name — `strata.toml` remains valid inside `.strata/` if needed. YAGNI.

### Alternative 2: INI / `.properties` format (SonarQube style)

Simpler, but cannot express nested tables (`default_variant.versions`)
without ad-hoc conventions. TOML is already a workspace dependency.

### Alternative 3: YAML (CodeQL/clangd style)

Most common in this space, but has type-coercion footguns in a file users
hand-edit, and adds a new parser dependency.

### Alternative 4: Honor `.gitignore` as the exclusion mechanism

Every surveyed ignore-file tool honors `.gitignore` natively, so the
scanner now does too (implemented alongside this decision): per-directory
`.gitignore` and `.ignore` files are honored at every tree level, with
`.ignore` taking precedence within a directory and deeper files
overriding shallower ones. `strata.toml` `extra_excludes` remains
additive-only on top — it can exclude but never re-include what ignore
files exclude. Global gitignore and `.git/info/exclude` sources, and
ignore files above the scan root, are not yet consulted.

## Consequences and trade-offs

### Positive consequences

- File selection becomes project-controllable without code changes;
  corpus work (vendored trees, fixtures) is unblocked.
- `default_variant` gives every variant-aware command a project-level
  baseline, exercising the `core::variant` dimension end-to-end.
- Config fingerprint in provenance makes "which config produced this
  fact" answerable.
- Warn-on-unknown-keys keeps the format extensible without breaking old
  Strata versions.

### Negative consequences

- A new file format to document and validate; hostile or sloppy configs
  in analyzed repos produce warnings users must learn to read.
- `strata.toml` inside an analyzed repo is itself scanned as a TOML file
  (harmless, but visible in inventories).
- Gitignore-style matching without full git semantics (global gitignore,
  `.git/info/exclude`, and ignore files above the scan root are not yet
  consulted; per-directory `.gitignore`/`.ignore` files are honored).

### Trade-offs

- Nearest-wins single config over EditorConfig-style layered fragments:
  simpler, covers monorepo roots; per-directory configs deferred.
- Hard error on `schema_version > 1` over warn-and-ignore: fails fast
  rather than silently mis-parsing a newer format.

## Evidence or research links

- Research note: [`../research/per-project-config-files.md`](../research/per-project-config-files.md)
- Implementation: `core/src/config.rs`, `core/src/scan.rs`
  (`scan_repository_filtered`), `cli/src/main.rs` (`strata config`,
  `strata scan` integration, `--variant` fallback),
  `cli/src/concepts.rs` (filtered context + provenance)
- Related decisions: [`variant-dimension.md`](variant-dimension.md),
  [`evidence-first.md`](evidence-first.md),
  [`no-universal-ir.md`](no-universal-ir.md)

## Assumptions and conditions

### Assumptions

- Strata remains a batch/static analyzer that never executes project code;
  config cannot request builds or command execution (enforced by schema:
  no command/exec keys exist).
- The `toml` crate (already a dependency) suffices for parsing.
- Config files are small; no streaming/lazy parsing needed.

### Conditions for revisiting

- If monorepo corpus targets need per-directory configs, adopt
  EditorConfig-style upward collection with glob-scoped sections.
- If `.gitignore` honoring lands, revisit whether `extra_excludes`
  should support re-include (`!`) semantics beyond git's parent-dir
  limitation.
- If plugins arrive, `[plugins.*]`/`[concepts.*]` tables need a schema
  version bump or reserved-key policy.

## Evidence basis

Format and precedence choices are grounded in the cited research note's
survey of prior art; the specific schema is new to Strata. Implemented
2026-12-06 with unit tests covering discovery, VCS-root stop, schema
validation, warn-on-unknown, gitignore-style matching, and fingerprint
stability.

## Last updated

2026-12-06
