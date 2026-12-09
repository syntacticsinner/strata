# Agent Session: Research & Planning — Contract Reconciliation and Decision Drafting

**Date:** 2026-12-09
**Session:** Long-horizon research/planning session per user request ("go one step at a time, finish and document it, go on the next one")

## Task Summary

**What was the task?**
A long research and planning session over the Strata repository: reconcile
planning artifacts with shipped code, then work through the open
contract/design questions one at a time, documenting each.

**What did you accomplish?**
Documentation-only work — no code changed. Outputs, in order:

1. **Backlog/contract reconciliation** — refreshed
   `docs/planning/research-backlog.md` statuses against shipped code
   (several "Open" items are now answered or advanced by implementation:
   provenance envelope, fact schema versioning, analysis-pass contract,
   diagnostics model, lockfile coverage, generated-code detection,
   materialized-graph first slice, corpus manifest proposal) and updated
   stale "Current state" sections throughout
   `docs/planning/integration-contracts.md` (§1, §2, §3, §5, §6, §7, §9,
   §10, §11, §12, §15).
2. **Ten decision records drafted** in `docs/decisions/` (nine Proposed,
   one Accepted), each grounded in code inspection:
   - [`provenance-evidence-envelope.md`](../decisions/provenance-evidence-envelope.md) — adopt the implemented `Provenance` envelope; producer certainty policy; explicit deferrals (structured assumption keys, certainty propagation, revision plumbing); path to promote `evidence-first`.
   - [`references-and-external-symbols.md`](../decisions/references-and-external-symbols.md) — `reference` fact family (resolved/candidate/external/unresolved) and `external:<language>:<qualifier>` identity form outside `EntityKey`.
   - [`canonical-build-model.md`](../decisions/canonical-build-model.md) — `core::build::project` canonical layer (`BuildProject`/`CanonicalTarget`/`BuildEdge`/`CanonicalPackage`/`BuildCommand`/`VariantSource`) that all seven build parsers lower into.
   - [`next-frontend-depth.md`](../decisions/next-frontend-depth.md) — C/C++ is the next frontend-depth milestone (tree-sitter-cpp + compile-command-driven variants + recorded preprocessor/libclang decisions); JS/TS ecosystem work folds into build-model/config; Java stays behind.
   - [`corpus-manifest.md`](../decisions/corpus-manifest.md) — `corpus/manifest.toml` format (`corpus_schema = 1`) and a six-project pilot list (ripgrep, Redis, caddy, pytest, VS Code subset, PostgreSQL subset) with alternates.
   - [`plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md) — `strata-<domain>/<version>` payload catalog, trust-taxonomy enforcement restated, plugin-fact provenance contract.
   - [`structured-query-results.md`](../decisions/structured-query-results.md) — `strata-result/1` envelope (status/limitations/coverage/page), `--format json|text` surface, structured error model, in-process query library.
   - [`analysis-orchestration.md`](../decisions/analysis-orchestration.md) — pass-graph scheduler contract (profiles, `depends_on` vs `invalidation_deps`), minimal `function_id` entity-key wiring, and context-insensitive param/return value summaries as the first interprocedural analysis.
   - [`diagnostics-model.md`](../decisions/diagnostics-model.md) — `Diagnostic` payload v2 (rule IDs, `EvidenceRef`s, variant/entity/scope fields, `CoverageGap`/`BackendUnavailable`/`Stale` kinds) making known-unknowns queryable.
   - [`storage-normalization.md`](../decisions/storage-normalization.md) — JSON payloads stay canonical; normalized columns only per demonstrated query pattern, with explicit corpus-measurement revisit triggers.
   - [`product-direction.md`](../decisions/product-direction.md) — **Accepted**: wedge sequence understanding → agent-facing → memory → change; read-only now / write-capable later; temporal identity "foundation now, feature later"; surfaces CLI-first, LSP most long-term useful, library later.
3. **Cross-doc updates** — `docs/decisions/README.md` index, `docs/risks-and-unknowns.md` (three unknowns → Resolved), `docs/planning/master-plan.md` open questions, `docs/planning/research-backlog.md` rows, `docs/planning/integration-contracts.md` pointers to the new records.

**Status:** Complete for this session's scope. All outputs are *proposed* unless noted; nothing is implemented.

## What You Inspected

- `docs/project-status.md`, `docs/planning/{README,master-plan,near-term-phase-2,mid-term-phase-3-4,long-term-vision,research-backlog,integration-contracts}.md`, `docs/risks-and-unknowns.md`, `docs/development/implementation-roadmap.md`, `docs/research/{README,frontend-and-search-substrate-options,real-world-corpus-projects,historical-entity-identity}.md`, `docs/decisions/{README,evidence-first}.md`, `docs/reports/README.md`
- Code: `core/src/{entity,diagnostics,passes,plugin,fact_store,semantic_model,dataflow}.rs` (targeted sections), `core/src/build/{mod,cargo}.rs`, `frontends/src/{callgraph,model}.rs`, `cli/src/*.rs` (grep-level)

## What You Changed

- Created: 8 files under `docs/decisions/`, this report
- Modified: `docs/planning/research-backlog.md`, `docs/planning/integration-contracts.md`, `docs/planning/master-plan.md`, `docs/risks-and-unknowns.md`, `docs/decisions/README.md`, `docs/project-status.md`

## What Remains

- **Accept/reject the Proposed records** — they are planning artifacts; the project owner should accept, amend, or reject each. `product-direction.md` is already Accepted (owner answers).
- **Implementation follow-ons** the records unblock, roughly in contract order: producer certainty/source_kind rollout → `reference` fact family → `BuildProject` lowering (Makefile/Cargo first) → `strata-result/1` envelope → diagnostics v2 + coverage gaps → scheduler contract fields → first interprocedural summaries → corpus runner.
- **Still-open backlog items** not touched this session: shared query API shape beyond the envelope, storage normalization decisions, WASM sandbox spike, LSP scope decision (Gate A), compiler-backed producer selection, rule-language study, privacy model for proprietary code, dreaming-derived exploratory questions.
- **Deferred-by-design:** structured assumption keys, certainty propagation machinery, `revision` plumbing, durable entity UIDs/`entity_match` facts, `strata-change-plan/1`, write-capable anything.

## Where to Look

- Start: `docs/decisions/README.md` (index of all records incl. statuses), then `docs/planning/integration-contracts.md` (updated current-state sections), `docs/planning/research-backlog.md` (refreshed statuses).
- Sequencing: `docs/planning/near-term-phase-2.md` (2A–2H) and `docs/planning/mid-term-phase-3-4.md` gates.

## Verification Performed

Documentation-only session; verification = code inspection to confirm claims (e.g. `Provenance` fields, `PluginTrust`/`PluginContext`/`SUPPORTED_PAYLOADS`, `EntityKey`, `Diagnostic`, `PASSES` registry, `SemanticFile` schema version 2, FTS5 `search_fts`, compile_commands/cmake_presets parsers). No build/test run — no code changed.

## Uncertainty

- The six Proposed records encode my recommended designs; alternatives are documented inside each but the owner may prefer different trade-offs (especially `next-frontend-depth` ordering and the corpus pilot list).
- Corpus pilot choices (caddy, pytest, VS Code/PostgreSQL subsets) are reasoned from research notes, not validated by actual fetch/build attempts.
- `external:` symbol qualifier uniqueness and `reference` fact volume on real projects are unmeasured — flagged as revisit conditions in the records.
