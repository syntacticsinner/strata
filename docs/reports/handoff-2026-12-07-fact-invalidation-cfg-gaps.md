# Handoff: Fact Invalidation + CFG Subset Gaps (2026-12-07)

## Task Summary

**What was the task?**
Continue autonomous development of the Strata repository per `docs/development/agent-kickoff-prompt.md`, working Phase 2 roadmap items from a clean `main`.

**What did you accomplish?**
Three merged increments:

1. **PR #76 — Phase 2.3 incremental invalidation, first slice.** Added `FactStore::delete_for_source(producer, source)` (exact file source or directory-prefix match, LIKE-escaped, returns row count) and wired replace-on-rerun storage into `strata dataflow`, `strata calls` (`calls::store_call_edges`), and `strata versions` so `--db` reruns replace prior facts for the analyzed scope instead of accumulating duplicates. Verified manually: two `strata dataflow --db` runs leave 6 facts, not 12.
2. **PR #77 — Rust CFG destructuring assignment.** `(a, b) = t` previously counted `a`/`b` as uses; `rust::cfg::gen_assign` + new `destructure_lhs` now bind leaf identifiers (skip `_`, recurse tuple/array/parenthesized, place expressions like `s.f`/`x[i]`/`*p` are uses). Removed the "destructuring assignment defines no variables" assumption.
3. **PR #78 — Python CFG match-pattern bindings.** `python::cfg::gen_match` emits pattern uses/defs per `case_clause` via new `case_pattern_parts`/`pattern_value_uses`: captures (`dotted_name` single ident), `*rest`/`**kw` splats, `as` aliases, and class/keyword/dict sub-patterns bind; class names and dotted value-pattern roots (`Color.RED`) are uses; `_`, keyword names, literal keys bind nothing. Match success remains unevaluated.

**Status:**
- [x] Complete (this session's increments; roadmap items remain open)

## What You Inspected

**Files examined:**
- `core/src/fact_store.rs` — schema, indexes, insert/query/export/import
- `cli/src/main.rs`, `cli/src/calls.rs`, `cli/src/concepts.rs`, `cli/src/facts.rs` — `--db` fact producers and provenance source/producer values
- `core/src/versions.rs`, `core/src/concepts.rs` — fact provenance scoping
- `frontends/src/rust/cfg.rs`, `frontends/src/python/cfg.rs` — CFG lowering gaps
- `tree-sitter-python-0.23.6/src/node-types.json` (cargo registry) — match-pattern grammar node kinds

**Documentation read:**
- `AGENTS.md`, `CONTRIBUTING.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `docs/development/agent-kickoff-prompt.md`, `docs/development/handoff-template.md`

## What You Changed

**Files created:**
- `docs/reports/handoff-2026-12-07-fact-invalidation-cfg-gaps.md` — this handoff

**Files modified (all merged via PRs #76–#78):**
- `core/src/fact_store.rs` — `delete_for_source` + 3 unit tests
- `cli/src/calls.rs` — replace-on-rerun in `store_call_edges`
- `cli/src/main.rs` — invalidation calls in `versions` and `dataflow`
- `cli/tests/integration.rs` — `call_edge_storage_is_replace_on_rerun`
- `frontends/src/rust/cfg.rs` — `destructure_lhs`, docs, test
- `frontends/src/python/cfg.rs` — `case_pattern_parts`, `pattern_value_uses`, docs, test
- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md` — status/changelog updates

## What Remains

**Unfinished work:**
- [ ] Phase 2.3: content-addressed caching, finer-grained invalidation, concept-classification invalidation (needs a per-repository scope — `concept_classification` facts store the concept name in `source` and repo-relative `entity.id` in JSON `data`, so neither producer+source nor LIKE scoping works today; a scope column or root recorded in provenance would be needed)
- [ ] Phase 2.3: `delete_for_source` is not variant-scoped — rerunning a producer on a source replaces facts under every variant; document or add variant-aware invalidation if multi-variant DBs become common
- [ ] Phase 2.2 remaining CFG gaps: Rust closures/`?` edges/labeled jumps/format-string captures/let-else; Python lambdas/nested scopes/decorators, `try` refinement, comprehension scoping (note: comprehension targets correctly stay non-defs — they are comprehension-local in Py3); Go func literals/type expressions/select+switch approximations/goto+labels/type-switch alias precision; C nested-expression assignments, goto/labels, preprocessor-conditional evaluation
- [ ] Phase 2.1: type information, Tier 4
- [ ] Phase 2.4: deeper Cargo semantics (non-string `[workspace.package]` fields, patch version-req compat + unused-patch reporting), more build systems
- [ ] Phase 2.5 plugin system, Phase 2.6 remaining CLI/tooling, Phase 3+

**Known issues:**
- None introduced this session.

**Uncommitted working-tree change (not mine):** `docs/handoff-2026-12-07-storage-indexes.md` was moved to `docs/reports/handoff-2026-12-07-storage-indexes.md` outside my commits (shows as `D` + untracked). Left as-is for the user to commit or discard.

## Where to Look

**For the next person working on this:**
- Start here: `docs/project-status.md` "What remains"/known gaps, then `docs/development/implementation-roadmap.md` Phase 2 statuses
- Key files: `core/src/fact_store.rs` (`delete_for_source`), `frontends/src/{rust,python,go,c}/cfg.rs` (`*_ASSUMPTIONS` constants enumerate remaining gaps precisely)
- Key functions: `FactStore::delete_for_source`, `rust::cfg::destructure_lhs`, `python::cfg::case_pattern_parts`

**For understanding the context:**
- `docs/architecture/analysis-engines.md`, `docs/decisions/variant-dimension.md`, `docs/decisions/per-project-config-file.md`
- Prior handoff: `docs/reports/handoff-2026-12-07-storage-indexes.md`

## Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace   # 164 core + 146 frontends + cli tests, all pass
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Manual: `strata dataflow tests/fixtures/vertical-slice/app/src/lib.rs --db /tmp/x.db` twice → 6 `reaching_definition` facts (not 12).

## What You Learned

- Fact `source`/`producer` columns determine invalidation scope: dataflow uses file path + analysis name, calls uses project root + per-language producer, versions uses per-file source under the scanned root (prefix delete works), concepts uses concept name + `concept-engine` (no repo scope).
- tree-sitter-python 0.23 match grammar: `case_clause` → `case_pattern` child; captures are `dotted_name` with ONE identifier; `keyword_pattern`'s first child is the attribute name; `class_pattern`'s first child is the class expression; `dict_pattern` keys are value-only. `node-types.json` in the cargo registry is the fastest way to learn grammar shapes.
- Python comprehension targets are correctly NOT defs (comprehension-local scope) — the documented "gap" is intentional; don't "fix" it.

## Uncertainty

- `delete_for_source` path matching is string-based: rerunning with a different path spelling (`./x.rs` vs `x.rs`, relative vs absolute) creates a parallel fact set rather than replacing. Same identity caveat as fact storage generally.
- Format-string captures (`println!("{x}")`) remain unmodeled in Rust CFGs — likely the next-easiest Rust gap; hook would be `collect_uses`/`string_literal` inside `token_tree`.

## Risks

- Replace-on-rerun deletes across variants for the same producer+source; users collecting multi-variant facts in one DB should use per-variant DBs (documented in `delete_for_source` rustdoc and roadmap 2.3).

## Documentation Updates

- Updated in each PR: `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`.
- This handoff created.

## Commits

```
4527576 - feat(core): add scoped fact invalidation for analysis reruns (PR #76)
d2444fc - feat(frontends): model Rust destructuring assignment in CFGs (PR #77)
595ba02 - feat(frontends): bind Python match case-pattern captures in CFGs (PR #78)
```

All merged to `main`.

## Next Steps

1. Read `docs/project-status.md` + roadmap Phase 2 statuses; pick the earliest unfinished increment.
2. Good next candidates: Rust format-string captures or let-else (`frontends/src/rust/cfg.rs`), Go `goto`/labels (`frontends/src/go/cfg.rs`), C nested-expression assignments (`frontends/src/c/cfg.rs`), or concept-classification invalidation scoping (needs a small schema/provenance decision).
3. Follow the kickoff prompt: feature branch, conventional commits, accumulate increments, PR at coherent boundaries, merge after CI.
