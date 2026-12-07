# Decision: Per-Directory Nested `strata.toml` Configs

**Status:** Accepted
**Date:** 2026-12-07

## Context and forces

Roadmap 2.6's last remaining item is per-directory nested `strata.toml`
configs. Today [`per-project-config-file.md`](per-project-config-file.md)
implements nearest-wins discovery: exactly one project config (plus
user-global defaults) applies to an entire invocation. Real repositories
are often monorepos where different subtrees need different scan
treatment — vendored fixtures in one component, generated output in
another.

Forces:

- The analyzed repository is untrusted input; a stray or malformed
  nested `strata.toml` must never break or silently redirect a scan.
- Exclusion semantics must stay additive-only, matching the existing
  rule that config exclusions can exclude but never re-include what
  `.gitignore`/`.ignore` files exclude.
- `[analysis]` settings (`enabled`, `default_variant`) are
  invocation-scoped — engines run once per command over a scope, not
  per file — so they cannot meaningfully vary by directory.

## Decision

When a scan is driven by a `ProjectConfig` (i.e. via
`ProjectConfig::scan_options`), the scanner additionally discovers
`strata.toml` files inside the scanned tree and applies their `[scan]`
settings to their subtree:

- `scan.extra_excludes`: **additive** — a path is excluded when the
  invocation-level config or any applicable nested config excludes it.
  Nested configs cannot re-include.
- `scan.generated_dirs`: **additive** — a file is tagged generated when
  any applicable config's patterns match (or it carries a generated
  marker).
- `scan.include_generated`: **nearest explicit setting wins** — the
  innermost config in the directory chain that sets the key decides;
  configs that leave it unset inherit. This is the only nested
  `[scan]` setting that can relax an ancestor's `false`.
- `[analysis]` and `root` in nested configs are ignored; a warning is
  recorded when `[analysis]` keys are present.
- A nested `strata.toml` that fails to parse is skipped with a warning
  rather than failing the scan (it may be an unrelated file that happens
  to share the name).
- The config file already applied at invocation level
  (`ScanOptions::applied_config`) is not re-loaded as nested.
- Scans not driven by a project config (`scan_repository`,
  `scan_repository_filtered`) do not discover nested configs.

Warnings from nested configs (parse problems, ignored `[analysis]`
settings, schema warnings) are collected into `Repository::warnings`.

## Alternatives considered

- **Full layering (nested config replaces ancestor `[scan]`):** rejected
  — it would let a nested config silently re-include files the root
  config deliberately excluded, weakening the additive-only guarantee
  and making exclusion reasoning order-dependent in a surprising way.
- **Apply `[analysis]` per directory:** rejected — engine gating and
  default variants are per-invocation concepts; per-directory engine
  selection has no coherent meaning for commands that analyze a whole
  tree in one pass.
- **Only honor nested configs at the scan root's own directory:**
  rejected — that is the existing nearest-wins behavior; the point of
  the feature is subtree granularity.
- **Hard-fail on malformed nested configs:** rejected — inconsistent
  with the defensive posture for untrusted input; the root config is
  explicitly discovered while nested files are encountered incidentally.

## Consequences and trade-offs

- Positive: monorepo subtrees can tune scan behavior without affecting
  siblings; semantics mirror `.gitignore` nesting closely enough to be
  predictable.
- Negative: scanning now reads and parses every `strata.toml` it
  encounters (bounded by directory count); `Repository` gains a
  `warnings` field; exclusion checking walks a config chain per entry
  (chains are shallow in practice).
- Trade-off: `include_generated` is the only setting where a nested
  config can relax an ancestor — chosen because generated-file tagging
  is a tagging concern, not a path-exclusion one.

## Evidence or research links

- Decision: [`per-project-config-file.md`](per-project-config-file.md)
- Research: [`../research/per-project-config-files.md`](../research/per-project-config-files.md)
- Code: `core/src/config.rs`, `core/src/scan.rs`

## Assumptions and conditions

- Assumes nested configs are rare enough that per-directory `is_file`
  checks and occasional TOML parses are negligible.
- Revisit if consumers need per-directory `[analysis]` semantics, or if
  warning volume from incidental `strata.toml` files proves noisy —
  a `scan.nested_configs = false` opt-out could be added then.
