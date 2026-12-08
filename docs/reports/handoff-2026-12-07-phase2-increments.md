# Handoff — 2026-12-07 — Phase 2 Increments: Fact Invalidation + CFG Labeled Jumps

**Date:** 2026-12-07
**Session type:** Autonomous session per `docs/development/agent-kickoff-prompt.md`
**PRs:** #82, #83 (both merged)

## Task Summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: continue Phase 2 roadmap work in small verified increments, committing locally, opening PRs at coherent boundaries, and merging once CI passes.

**What did you accomplish?**
Five increments across two merged PRs:

- **PR #82** (`feature/phase2-increments`, merged as `25d7678`):
  - `feat(storage)`: `strata concepts --db` now replaces prior `concept_classification` facts for the analyzed repo scope (roadmap 2.3). `cli::concepts::store_classifications` takes a `scope: &Path`, stamps it as fact provenance `source` (concept name remains in the fact payload), and calls `FactStore::delete_for_source` before inserting. `core::concepts::PRODUCER` (`"concept-engine"`) names the producer.
  - `perf(storage)`: composite `idx_producer_source` index on `facts(producer, source)` backing invalidation deletes.
  - `feat(frontends)`: Go `break L`/`continue L` resolve to the enclosing labeled `for`/`switch`/`select` via `label_targets`/`pending_label` in `go::cfg`; invalid label uses fall back to innermost binding.
  - `feat(frontends)`: Rust `break 'a`/`continue 'a` resolve to the enclosing labeled loop via `label_targets`/`register_loop_label` in `rust::cfg`; `label` subtrees no longer leak identifiers as variable uses.
- **PR #83** (`feature/c-cfg-goto-labels`, merged as `21b2cd2`):
  - `feat(frontends)`: C `goto`/labeled statements modeled in `c::cfg` — labels get entry blocks, forward gotos resolve via `pending_gotos`, dead-code labels revive only when goto-targeted; `gen_seq`/`gen_case` no longer stop at dead fallthrough; `goto_statement` added to `is_statement_kind`. Includes a `style` fix commit for needless borrows caught by CI clippy.

**Status:** Complete for this session's increments. Phase 2 remains "Started" overall.

## What You Inspected

**Files examined:**
- `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`, `docs/risks-and-unknowns.md`, `docs/decisions/branching-strategy.md`, `CONTRIBUTING.md`, `docs/development/agent-kickoff-prompt.md`
- `core/src/fact_store.rs` (schema, indexes, `delete_for_source`, queries)
- `core/src/concepts.rs` (`classify` provenance), `cli/src/concepts.rs` (`store_classifications`), `cli/src/main.rs` (`concepts` command), `cli/tests/integration.rs`
- `frontends/src/{go,rust,c}/cfg.rs` and their `node-types.json` grammars (tree-sitter-rust 0.24.2, tree-sitter-c 0.24.2) for label/goto node shapes

## What You Changed

**Files created:**
- None (updates to existing files)

**Files modified:**
- `core/src/concepts.rs` — added `pub const PRODUCER`
- `cli/src/concepts.rs` — `store_classifications` signature + invalidation
- `cli/src/main.rs` — pass repo path to `store_classifications`
- `cli/tests/integration.rs` — updated call; new `concept_facts_replace_on_rerun` test
- `core/src/fact_store.rs` — `idx_producer_source` index + `invalidation_index_exists` test
- `frontends/src/go/cfg.rs`, `frontends/src/rust/cfg.rs`, `frontends/src/c/cfg.rs` — labeled jumps / goto+labels + tests + doc comments/assumptions strings
- Docs: `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`

## What Remains

**Unfinished work (roadmap, earliest first):**
- 2.1: type information / Tier 4+ for all languages (large)
- 2.2 CFG gaps still open: Rust closures/`?` edges/control-flow exprs in value position; Python lambdas/nested scopes/decorators, `try` precision, comprehension targets; Go `func_literal` bodies, type expressions, `select`/`switch` approximations (`fallthrough`, type-switch alias conflation); C ternary/logical/comma straight-line, assignments-in-expressions uses-only, `case` ranges, `longjmp`/`setjmp`. Also finer liveness/dead-store granularity, expression-level available expressions, abstract interpretation, context sensitivity.
- 2.3: broader graph indexes for other fact types, content-addressed caching, finer-grained invalidation
- 2.4: deeper Cargo semantics (non-string `[workspace.package]` fields, patch version-req compatibility/unused-patch reporting, alternate dep sources); CMake depth
- 2.5: plugin system (not started — large)
- 2.6: per-directory nested `strata.toml` configs (last remaining item there)
- 2.7: Python build-configuration derivation noted as the only variant-producer gap (Python has no conditional-compilation analog — likely needs a decision on whether anything is actionable)

**Known issues:** none introduced.

**Follow-up tasks:**
- [ ] Next smallest CFG gap (e.g., C ternary/`&&`/`||` short-circuit branching, or Rust `?` edges) — same pattern as this session's labeled-jump work
- [ ] Per-directory nested `strata.toml` (roadmap 2.6 tail)

## Where to Look

**For the next person working on this:**
- CFG lowering: `frontends/src/{rust,go,c,python}/cfg.rs` — each documents its supported subset and `*_CFG_ASSUMPTIONS`
- Fact invalidation: `core/src/fact_store.rs::delete_for_source`, producers stamp `Provenance.source` with the analyzed scope
- Labeled-jump pattern (reusable): `label_targets` map + `pending_label`/pre-scan + innermost fallback — see `go::cfg` and `rust::cfg`; C uses `labels`/`pending_gotos`/`goto_targets` like Go's goto support

## Verification Performed

**Tests run:**
```bash
cargo build --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

**Results:**
- All passed locally and in GitHub Actions CI on both PRs. One CI failure occurred on PR #83 (clippy `needless_borrow` in new C cfg tests — `graph_for` already returns `&FunctionGraph`); fixed and re-merged.

## What You Learned

**Surprises or discoveries:**
- The labeled-jump pattern (label_targets map + pre-scan + innermost fallback) is reusable across languages
- Concept classification invalidation requires provenance.source to be the analyzed scope, not the concept name

## Uncertainty

**What you couldn't verify:**
- `provenance.source` for concept facts changed from concept name to repo-root path; the concept name survives only inside the fact JSON payload (`"concept"` field). Nothing else consumed the old source value, but export/import consumers should be aware.
- Invalidation matching is string-based on the path as passed on the CLI; different spellings of the same directory (`./x` vs `x`) won't match — same limitation as existing producers.
- Label-name extraction relies on tree-sitter `label`/`statement_identifier` node shapes verified only for the pinned grammar versions (tree-sitter-rust 0.24.2, tree-sitter-c 0.24.2, tree-sitter-go).

## Risks

**Risks introduced:**
- None

## Documentation Updates

**Documentation created:**
- `docs/reports/handoff-2026-12-07-phase2-increments.md` — This handoff

**Documentation updated:**
- `docs/project-status.md` — Updated for new CFG capabilities and fact invalidation
- `docs/repository-map.md` — Updated with new changelog entries
- `docs/development/implementation-roadmap.md` — Updated Phase 2 statuses

## Commits

**Commit messages:**
```
25d7678 - merge PR #82: feature/phase2-increments
21b2cd2 - merge PR #83: feature/c-cfg-goto-labels
```

**Branch:**
feature/phase2-increments, feature/c-cfg-goto-labels (both merged)

## Next Steps

1. Read `docs/project-status.md` and `docs/development/implementation-roadmap.md` to understand current state
2. Continue Phase 2 roadmap items — see "What Remains" section above
3. Follow the agent kickoff prompt: feature branch, conventional commits, accumulate increments, PR at coherent boundaries, merge after CI
