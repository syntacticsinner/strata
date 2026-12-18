# Audit — Post–Round-10 Feature Commits (X9/X12 slices)

**Date:** 2026-12-17
**Scale:** Scoped diff audit (single-commit granularity)
**Type:** Correctness / soundness review of landed changes
**Scope:** Commits `a59f7c0..c107ea3` on `main` — the work landed after the
PRs #353–#363 batch audit (`ee1ffd5`):

- `a59f7c0` fix(python): admit aliased enum-base imports (AUDIT-FE-002)
- `a039fb0` fix(rust): count unit-variant arms in match catch-all exclusion (AUDIT-FE-003)
- `497466e` + `292e146` fix/feat(dataflow): `reaches_exit` error-only region + `propagation_exits` (AUDIT-DF-010 resolution)
- `0d70e55` feat(dataflow): suppress panic edges proven safe by variant state (X9)
- `01e362a` feat(rust): panic-method edges inside macro token trees (X9)
- `c107ea3` feat(rust): same-variant or-pattern pinning (X12)

Docs-only commits (`39046f4`, `1f83c3f`, `1ac42ce`, `ee1ffd5`) excluded
from line-level review.

## Coverage

**Inspected:**
- `core/src/dataflow.rs` — `ErrorEdge`/`PanicCall`, `error_path_analysis`
  grouping + suppression, `variant_envs`, `is_option_some`/`is_result_ok`,
  `propagation_exits` consumption
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` bump (9 → 10)
- `frontends/src/rust/cfg.rs` — `panic_method_edges`, `may_exit_edge`
  downgrade, `panic_method_calls`, `panic_call_info`,
  `panic_token_calls`/`panic_calls_in_token_tree`, `try_split`,
  `diverging_macro_exit`, `pattern_variant`/`variant_pattern_total`
  or-pattern arms, `match_catch_all_refinement`
- `frontends/src/python.rs`, `frontends/src/{c,js,java,go}/cfg.rs` —
  `ErrorEdge` literal updates, Python `EnumBases::admits`, Python
  `raise`/`return` propagation-exit marking
- Live CLI verification on `/tmp/strata-x9/*.rs` fixtures (suppression
  matrix, macro token trees, or-patterns)

**Not inspected:** non-Rust `panic_calls` producers (none exist — all
other frontends pass `None`), corpus-scale performance of the four
added must-fixpoints, Python/JS/Java/C++ `propagation_exits` edge cases
beyond fixture verification.

## Findings

### AUDIT-DF-011 — Token-tree panic scan missed chained receivers; could suppress an unproven inner panic

- **Kind:** Observed defect (soundness, narrow trigger)
- **Severity:** Medium
- **Confidence:** Certain (reproduced shape verified by test)
- **Status:** Resolved (same-session fix + regression test)
- **Location:** `frontends/src/rust/cfg.rs` `panic_calls_in_token_tree`
  (introduced in `01e362a`)

`panic_calls_in_token_tree` matched only `IDENT . IDENT (..)` windows.
In `println!("{:?}", x.unwrap().unwrap())` the second `unwrap`'s
receiver is the `()` token_tree of the first call — the window
`[token_tree, ".", "unwrap", token_tree("(")]` did not match, so the
inner panic call was never recorded. With `x: Option<Option<i32>>`
proven `Some` by a match arm, the edge's only recorded call was the
safe outer `unwrap` → `error_path_analysis` suppressed the edge even
though the inner `unwrap` on the unproven payload could panic.

**Resolution:** the scan now also matches `token_tree . IDENT (..)`
(chained/parenthesized/index receivers) and records `receiver: None`,
which is never a suppression candidate. Regression coverage:
`panic_methods_in_macro_token_trees_record_edges` asserts
`x.unwrap().unwrap()` inside a proven-`Some` arm still reports.

**Residual (accepted, documented):** turbofish spellings
(`x.unwrap::<T>()`) and other non-`IDENT . IDENT (` shapes inside
token trees remain unrecorded — an under-approximation consistent with
the documented spelling-based heuristic; it cannot cause wrong
suppression by itself.

### Positive observations

- **Suppression grouping is conservative by construction:**
  `error_path_analysis` requires *every* `(from,to)` record to carry
  non-empty `panic_calls`; `?`/catch/assert/diverging producers keep
  `panic_calls: None`, `may_exit_edge` downgrades panic-only records
  when assert producers share the edge, and producer order does not
  matter. Verified live (`mixed_try` fixture).
- **Block-redefinition guard** prevents stale entry-env proofs;
  non-identifier receivers are never suppression candidates.
- **`variant_pattern_total` or-pattern arm** is safe for mixed
  or-patterns: `pattern_variant` returns `None` for them first, so
  catch-all exclusion still bails via `may_match`.
- **Cache discipline:** `CACHE_FORMAT_VERSION` bumped 9 → 10 for the
  `ErrorEdge`/`propagation_exits` payload additions. Behavior-only
  changes (extra refinements, more edges) do not bump — consistent
  with prior convention; crate version salts keys on release.

## Assessment

The six feature commits are sound within their documented heuristic
limits. One real soundness defect was found and fixed in-round
(AUDIT-DF-011). No new open findings.

## Recommendations

1. When extending token-tree scanning, keep the invariant: any
   panic-method shape that cannot name a plain-variable receiver must
   record `receiver: None` — never omit the call.
2. Consider a corpus-scale smoke run of `strata dataflow --analysis
   error-path` on a Rust-heavy repo to sanity-check the four
   must-fixpoints' cost (currently unmeasured).
