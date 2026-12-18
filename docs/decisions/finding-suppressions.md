# Decision: Finding Suppressions via `strata.toml` (Capability X28 first slice)

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

The capability catalog's X28 asks for a suppression mechanism —
project-configured rules that quiet known-noise findings with optional
expiry — feeding the finding-lifecycle story (X3 baselines, X34 CI
gates). Findings today are either all reported or all gated; there is
no triage layer between "analyzer emitted it" and "CI fails on it".

Forces:

- **Facts must not be deleted or hidden at the store layer.**
  Suppression is a *reporting* concern: `strata explain`, `strata
  dossier`, `strata export`, and downstream consumers still need the
  underlying facts. Filtering belongs at presentation surfaces.
- **Diagnostics v2 (`rule_id`) has not landed** — the diagnostics-model
  decision is still Proposed, so suppressions cannot key on stable
  rule ids yet. Fact-family names (and diagnostic kinds) are the only
  stable vocabulary available today.
- **Expiry matters.** Suppressions without `until` decay into permanent
  blindness; the catalog explicitly lists expiry as part of the item.
- **CI-gate semantics must stay honest.** A suppressed finding that is
  genuinely new must not fail the gate, but the suppression must be
  *visible* in output — silent filtering would hide triage decisions.

## Decision

- **`[[suppress]]` array-of-tables in `strata.toml`** (project configs;
  global configs warn-and-ignore like other project-only sections):

  ```toml
  [[suppress]]
  finding = "dead_store"      # required: finding fact-family name, or "diagnostic"
  kind     = "parse_error"    # optional: narrows `finding = "diagnostic"` to one diag kind
  entity   = "src/lib.rs"     # optional: case-insensitive substring on the finding's entity text
  until    = 2026-12-31       # optional TOML local date; expired entries never match
  note     = "tracked in #123"
  ```

  (`path`/file scoping is deliberately absent in v1: finding facts are
  function-scoped and carry no file path — file-level narrowing needs
  the diagnostics-model `rule_id`/`evidence` work first.)

- **Matching is conjunctive**: every populated field must match.
  `entity` is a plain case-insensitive substring match against the
  finding's entity text (function name plus subject context) — no
  glob engine; gitignore-style matching is available via the existing
  `Gitignore` matcher if precision demands it later).
- **`core::suppress` owns the semantics**: `Suppression` (parsed form),
  `matches(rule, diag_kind, entity_text, today)` and
  `partition_suppressed` helpers. `today` is injected (`jiff::civil::
  Date`) so tests are deterministic; expiry compares `until >= today`.
- **First-slice surface: `strata findings`.** Suppressed finding keys
  are partitioned out of list output and out of the "new findings"
  gate computation for `--baseline`/`--compare`/`--base`; output
  reports the suppressed count so triage stays visible. `--record`
  keeps recording the raw set (baselines stay suppression-agnostic —
  suppression is a view-layer concern, and re-recording under a
  different config would churn baselines).
- **Not suppressed in v1**: `strata diagnostics` listing, `strata
  dead-code`, `--sarif`, `--variant-diff` (documented follow-ups —
  sarif consumers arguably want suppressed findings marked rather than
  dropped, which needs the diagnostics-model work first).

## Alternatives considered

- **Inline `// strata-ignore` comments**: rejected — duplicates the
  `[[suppress]]` config story, scatters policy through source, and
  collides with the X18 comment-fact archaeology taxonomy.
- **Suppress at fact-insert time**: rejected — destroys evidence;
  `explain`/`dossier`/`export` would silently lose findings.
- **Wait for `rule_id` (diagnostics v2)**: rejected for the first
  slice — fact-family names are coarse but stable today, and the
  config schema (`finding`/`kind` fields) migrates cleanly onto rule
  ids later.

## Consequences

- `strata.toml` gains a fourth top-level section family; unknown-key
  warnings cover typos inside `[[suppress]]` entries.
- Suppression expiry uses the analysis host's local date — clock skew
  or `SOURCE_DATE_EPOCH`-style reproducible-build concerns are
  documented as accepted for v1.
- **Amended 2026-12-13 — `path` glob field:** `[[suppress]]` entries
  accept an optional `path` glob matched against the finding fact's
  provenance `source`, relativized to the config root (`cli::findings`
  passes `(FindingKey, path)` pairs through `suppressions_for`).
  Matching uses a small dedicated glob matcher (`path_glob_match`):
  `*`/`?` stay within a path component, `**` crosses directories
  (a leading `**/` also matches zero directories), and slash-free
  patterns match the basename — so `path = "legacy/**"`,
  `path = "*.generated.c"`, and `path = "src/gen"` all behave as users
  expect. Backslashes normalize to `/` and patterns match the
  provenance `source` relativized to the config root. `path` composes
  conjunctively with `finding`/`kind`/`entity`.
- `--record` baselines include suppressed findings; the gate filters
  them at diff time, so baselines remain valid across config changes.
- **Amended 2026-12-18 — diagnostics surface + `rule_id`:**
  `strata diagnostics` now applies `[[suppress]]` rules
  (`cli::diagnostics::apply_suppressions`): `finding = "diagnostic"`
  entries partition matching diagnostics out of the listing with the
  suppressed count reported in text and `coverage.suppressed` in the
  `strata-diagnostics/1` payload. `[[suppress]]` gains an optional
  `rule_id` field — an exact match on `Diagnostic.rule_id` (`F401`,
  `E0106`, `no-unused-vars`, `rust.parse.unexpected-token`, ...) —
  composing conjunctively with `kind`/`entity`/`path`. For
  diagnostics, `entity` substrings match `"<producer> <file>"` and
  `path` globs match the diagnostic's file relativized to the config
  root. `strata findings --sarif`/`--variant-diff` remain raw per the
  original decision.
- **Amended 2026-12-18 — `strata dead-code` listing:** the
  dead-code report partitions `[[suppress]]`-matched findings out
  of its listing (`rule_id = "deadcode.unreachable-function"` +
  `entity` substring on the finding's `fact:symbol:` premise ids —
  never the raw message, whose boilerplate would match every rule —
  `kind`/`path` compose as usual); suppressed counts appear in text and
  `results.suppressed` in the `strata-result/1` payload. `--store`
  persists the raw set — stored diagnostics stay
  suppression-agnostic and `strata diagnostics` partitions at view
  time. `strata dossier`/`strata bundle` remain raw: they are
  per-entity evidence surfaces where hiding findings would defeat
  the command's purpose (same posture as `--record`/`--sarif`).
- **Amended 2026-12-18 — pagination-aware diagnostics:**
  `strata diagnostics` now collects via
  `cli::diagnostics::collect_filtered`, which applies suppression
  *during* keyset pagination: pages are fetched until `--limit`
  **active** diagnostics are collected or the store is exhausted, so
  suppressed rows no longer consume limit slots and `coverage.suppressed`
  counts every suppressed row up to the returned cursor (each row
  counted exactly once — the cursor resumes at the last consumed row
  id). `apply_suppressions` remains for post-hoc partitioning of an
  already-collected report.
