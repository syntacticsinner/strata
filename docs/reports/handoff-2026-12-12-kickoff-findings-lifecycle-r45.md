# Handoff — Kickoff Work Session (Findings Lifecycle, Rounds 4–5)

## Task Summary

**What was the task?**
Autonomous `/kickoff night` work session: run the per-round loop over
the capability-catalog findings-lifecycle queue
(`docs/planning/capability-extensions.md`) and the open audit-finding
queue, verify each increment, PR at round boundaries, merge on green
CI.

**What did you accomplish?**
Resumed from the prior session's handoff and completed three rounds:

- **Round 4 (PR #300, merged):** X27 remainder — canonical
  `fact:{type}:{key}` `derived_from` link scheme in
  `core::explain` (`fact_ref`/`positional_ref`/`resolve_links`,
  `MAX_DERIVED_FROM`=32); oracle diagnostics and use-def-chain /
  `uninitialized_use` dataflow facts now record premise links;
  `strata explain` resolves links to stored-fact match counts. X29
  remainder — `core::findings::finding_clusters` union-find clustering
  across taint-source, `(function, variable)`, and function causes;
  `strata clusters` queries all finding fact types. X2 first slice —
  `core::deadcode::dead_functions` + `strata dead-code <db> [--store]`
  reachability over `call_edge`+`call_candidate` from `main`/test
  roots; unreachable functions → `strata-dead-code` diagnostics at
  `Certainty::Likely`.
- **Round 5 (PR #301, merged):** X7 remainder —
  `core::oracles::dependency_spec_sanity` per-ecosystem plausible-spec
  check on `dependency_version` facts. X34 first slice —
  `strata findings --base <git-ref>` materializes a base store via
  temp `git worktree` + `analyze` (`--with-dataflow`/`--with-callgraph`
  forwarded) and diffs findings with CI-gate exit semantics.
- **Audit disposition:** AUDIT-DF-001 marked Wontfix/accepted in
  `docs/audits/findings-index.md` (name-keyed variable identity is the
  documented module-wide assumption; DefId-keyed lattices are a
  separate larger change).

**Status:** Complete for the rounds run; the queue is not exhausted —
see "What Remains".

### What You Inspected

- `docs/planning/capability-extensions.md` — the X-item queue and
  per-row status/dependency columns
- `docs/audits/findings-index.md` — open findings (AUDIT-DF-001 was
  the only open dataflow finding)
- `core/src/fact_store.rs`, `core/src/explain.rs`,
  `core/src/findings.rs`, `core/src/oracles.rs`,
  `core/src/deadcode.rs` (new), `core/src/deps.rs` — fact shapes,
  provenance envelope, finding identity, oracle checks, dep specs
- `cli/src/{oracles,dataflow,explain,clusters,deadcode,findings,
  analyze,calls,corpus,concepts}.rs`, `cli/src/main.rs` — command
  surfaces and pass wiring
- `frontends/src/python_project.rs`, `core/src/semantic_model.rs` —
  confirmed module/file-scope calls are not recorded as call edges
  (drove the dead-code entry-point model's disclosed limitations)
- `docs/decisions/{finding-explanation-surfaces,finding-baselines,
  model-consistency-oracles,analysis-orchestration,
  uninitialized-use-analysis}.md` — prior constraints

### What You Changed

**Files created:**
- `docs/decisions/finding-derivation-links.md` — `fact:` link scheme
  decision (PR #300)
- `docs/decisions/dead-code-entry-points.md` — entry-point model
  decision (PR #300)
- `core/src/deadcode.rs`, `cli/src/deadcode.rs` — X2 implementation
  (PR #300)

**Files modified (across PRs #300/#301):**
- `core/src/{explain,findings,oracles,lib}.rs` — link scheme,
  `finding_clusters`, `OracleFinding` + spec-sanity check, module reg
- `cli/src/{oracles,dataflow,explain,clusters,deadcode,findings,
  lib,main}.rs` — premise-link producers, link resolution display,
  generalized clusters, dead-code command, `--base` mode, wiring
- `docs/{project-status,repository-map}.md`,
  `docs/planning/capability-extensions.md`,
  `docs/development/implementation-roadmap.md`,
  `docs/decisions/README.md` — status/map/roadmap updates
- `docs/audits/findings-index.md` — AUDIT-DF-001 → Wontfix (this
  branch, uncommitted at handoff time — see below)

**Dependencies added:** none.

### Verification Performed

- `cargo build --workspace --all-targets` — clean
- `cargo test --workspace` — all green (incl. new unit tests for link
  resolution, clusters, dead-code, spec sanity)
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo fmt --all -- --check` — clean
- `strata findings --base HEAD --with-dataflow` smoke-tested
  end-to-end on a fixture git repo: correctly reported new
  `dead_store`/`unused_variable` findings, exit 1
- CI: PRs #300 and #301 both merged with all checks green

### What Remains

Next batch to select (queue order is judgment, not strict):

- **X28** suppression mechanism (`strata.toml` rule/entity
  suppressions + expiry) — Proposed; depends on diagnostics v2
  `rule_id` which has not landed; config-schema work
- **X30** coverage maps as facts — Proposed; blocked on
  diagnostics-model decision acceptance
- **X16** test-impact mapping — Proposed; test-entity recognition +
  `reference` join on one language (the dead-code test-attribution
  heuristics in `core::deadcode` are a reusable starting point)
- **X18** workaround/suppression archaeology — Proposed; needs comment
  facts (comments are not currently stored as facts — new fact family
  or producer required)
- **X32** counterfactual impact query — Proposed; compose call graph +
  reach + variants
- **X33** watch/incremental daemon — Speculative
- **X36–X39** evaluation harnesses — X39 agreement report is
  Speculative and needs external-analyzer runs
- Depth items X8–X15, X21–X26 remain Proposed/Speculative/Research —
  larger engines, mostly blocked on solver/identity research
- X27/X29/X2/X7/X34 remainders noted in their capability rows:
  remaining `derived_from` producers, file-level orphanage,
  visibility-aware dead-code roots, import-resolution/build-path
  oracles, `--definitions`/`--profile`/`--variant` forwarding for
  `findings --base`, findings-delta PR comments

### Where to Look

- Queue: `docs/planning/capability-extensions.md` (X-items table)
- This session's decisions: `docs/decisions/finding-derivation-links.md`,
  `docs/decisions/dead-code-entry-points.md`
- Link scheme + resolution: `core/src/explain.rs` (`fact_ref`,
  `positional_ref`, `resolve_links`, `MAX_DERIVED_FROM`)
- Dead-code model: `core/src/deadcode.rs` (`entry_point`,
  `dead_functions`), command `cli/src/deadcode.rs`
- `--base` implementation: `cli/src/findings.rs` (`run_base`, `git`)
- Spec sanity: `core/src/oracles.rs` (`dependency_spec_sanity`,
  `spec_plausible`)

### Uncertainty

- `strata findings --base` analyzes the base ref with default
  `analyze` passes plus forwarded `--with-*` flags; finding coverage
  parity with the current store depends on the user passing matching
  flags (documented in the capability row).
- Dead-code false-positive classes are disclosed in provenance
  assumptions but unmeasured on real corpora — a corpus run would
  calibrate the entry-point heuristics.
- `dependency_spec_sanity` is deliberately permissive; ecosystem
  edge cases (npm alias specs, python direct references) are skipped
  rather than flagged.
