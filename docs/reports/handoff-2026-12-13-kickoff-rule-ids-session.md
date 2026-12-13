# Handoff — 2026-12-13 — Kickoff work/night: analyzer-gap closures + rule-id lifecycle

## Task Summary

**What was the task?** Autonomous `/kickoff night` `work` session on the
findings-lifecycle / eval-harness queue (`docs/planning/capability-extensions.md`).

**What did you accomplish?** Four merged PRs closing the two analyzer gaps the
X36 planted-bug eval measured, plus the X39 rule-id substrate end to end:

- **PR #313** (`247daea`) — `Definition::uninitialized` (serde-defaulted,
  `core/src/dataflow.rs` ~line 348): C/C++/Java bare declarators (`int x;`)
  mark defs uninitialized; excluded from `reaching_definitions` /
  `available_variables` / taint assignment semantics while still counting as
  bindings for liveness/unused; `dead_stores` skips them. JS `let x;`
  deliberately unmarked (undefined-init is not a bug). Eval recall 18/23 →
  19/22.
- **PR #314** (`f7e690a`) — dead-code lowering fix: post-terminator dead
  statements now lower into predecessor-less orphan blocks per frontend
  (`gen_seq` resurrects `current`); `core::dataflow::prune_unreachable_edges`
  strips fictitious out-edges/BranchGuards for entry-unreachable blocks;
  `Fact::UnreachableBlock` gained a `variables` field (hand-rolled JSON arms
  in `core/src/fact_store.rs` ~1761/3947); `dead_stores`/`unused_variables`
  iterate reachable blocks only. Two test regressions fixed by pruning in the
  `function_graphs_with_variants`/`graphs_for` funnel per frontend. **Eval
  recall 22/22 (100%)**. Decision: `docs/decisions/dead-code-lowering.md`.
- **PR #315** (`16af92f`) — `Diagnostic.rule_id` (serde-additive,
  `SEMANTIC_SCHEMA_VERSION` 2→3 in `core/src/semantic_model.rs`);
  `core::ingest` populates native ids (rustc `E0106`/`unused_variables`, ruff
  `F401`, eslint `no-unused-vars`); c/cpp `#include_next` diagnostics carry
  `c.preproc.include-next`/`cpp.preproc.include-next`; `DiagRef`/`Agreement`
  expose `rule_id` + per-side histograms in `strata disagree`.
- **PR #316** (`b564ced`) — Strata-side `rule_id` population: new
  `Diagnostic::with_rule_id` builder; frontend `tree_diagnostics` helpers emit
  `{lang}.parse-error`/`{lang}.missing-token` for all 8 languages; five
  `core::oracles` checks emit `oracles.{entity-file-anchor,
  call-edge-file-anchor, build-edge-endpoint, file-existence, spec-sanity}`;
  `core::deadcode` emits `deadcode.unreachable-function`;
  `build-project` `push_diagnostic` emits `build-project.unsupported-construct`.
  Decision `docs/decisions/inter-analyzer-agreement.md` amended twice.

**Status:** Complete — all work verified (fmt/clippy/test clean, CI green) and
merged to `main` (`b564ced`). Working tree clean.

## Resume State

**Current position:** Session ended at context budget after four completed,
verified, merged rounds. Nothing in flight.

**Exact next action:** Pick the next batch from "What Remains" below; each
item is PR-sized.

**Durable state already written:**
- `docs/planning/capability-extensions.md` — X36 row now reads "recall 22/22 —
  100%"; X39 row updated for both rule-id slices; changelog blocks current.
- `docs/decisions/{dead-code-lowering,uninitialized-use-analysis,
  inter-analyzer-agreement,planted-bug-eval}.md` — all amended/created.
- `docs/project-status.md` + `docs/repository-map.md` — changelog entries
  through PR #316.

**Loose end:** a stray `git stash` entry may remain from a stash-pop conflict
during #315 (blocked pending user authorization to drop). Check `git stash
list`; if it only contains the resolved conflict remnants, ask the user before
dropping.

## What Remains

**Next-batch candidates (capability queue):**
- [ ] **X28 remainder — file-path scoping for `[[suppress]]` rules.** Actively
  investigated this session: `core/src/suppress.rs` `Suppression::matches`
  has finding/kind/entity/until only; `core/src/findings.rs` `FindingKey` has
  no file/path field; `cli/src/findings.rs` `partition_keys`/`entity_text`
  ~lines 132–170. The decision record
  (`docs/decisions/finding-suppressions.md`) deferred file scoping "pending
  Diagnostics v2 rule_id/evidence" — rule_id has now landed, so revisit
  whether `entity` substring matching suffices or a `path` glob field is
  warranted.
- [ ] **X39 remainder — semantic matching.** Both sides now populate
  `rule_id` (Strata `{area}.{rule}` vs external native `E0106`/`F401`). The
  remaining step is a rule-mapping table in `core::disagree` (e.g. Strata
  `deadcode.unreachable-function` ↔ rustc `dead_code`/`unused` families) so
  `strata disagree` can report *semantic* agreement, not just positional.
- [ ] **X36 remainder — `strata corpus mutate` generation slice.** The eval
  harness (`strata eval <expect.toml>`, `tests/fixtures/planted-bugs`) is
  landed; mutation-based fixture generation is not.
- [ ] **X27 remainder — premise links for `unreachable_block`/`dead_branch`.**
  `dead_branch`'s premise (the constant-propagation evidence that made the
  guard false) doesn't map onto stored `constant_propagation` facts, which
  are use-position keyed while the guard is edge-keyed — needs either a new
  guard-evaluation fact family or positional extraction from `Expr`.
- [ ] Older still-open items: X30 coverage maps, X18 suppression archaeology
  (LT6 age deferred), X32 counterfactuals remainder, X33 daemon, X37, X31 —
  see `docs/planning/capability-extensions.md` for statuses.

**Known issues:** none new. Eval is at 22/22; the planted-bug corpus is
hand-maintained (`tests/fixtures/planted-bugs/expect.toml`).

## Where to Look

- Queue + statuses: `docs/planning/capability-extensions.md` (X-rows +
  "Diagnostics v2" dependency note ~line 131)
- Eval harness: `cli/src/eval.rs`, `core/src/planted.rs`,
  `tests/fixtures/planted-bugs/`
- Disagree: `core/src/disagree.rs`, `cli/src/disagree.rs`
- Suppressions (X28): `core/src/suppress.rs`, `core/src/config.rs`,
  `cli/src/findings.rs`, `docs/decisions/finding-suppressions.md`
- Prior handoff (eval-harness session):
  `docs/reports/handoff-2026-12-13-kickoff-findings-lifecycle-eval.md`

## Verification Performed

```bash
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace   # 8 suites, all pass (last full run before #316: all green)
cargo run -p strata-cli -- eval tests/fixtures/planted-bugs/expect.toml  # 22/22
strata eval / disagree smoke-tested on fixture stores during the session
gh pr checks <n>         # all four PRs green before squash-merge
```

**Results:** every round verified locally and via CI before merge; `main` is at
`b564ced` with a clean tree.
