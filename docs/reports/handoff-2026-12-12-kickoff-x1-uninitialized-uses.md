# Handoff — Kickoff Work Session (auto effort, focus: none → capability X1)

## Task Summary

**What was the task?**
Autonomous `/kickoff` session — type `work` (default), effort `auto`
(no args; batch sizing per `agent-session-types.md` medium-equivalent:
one complete roadmap item + adjacent increments per round, one PR at
the round boundary).

**What did you accomplish?**
- **Round 1 — capability X1 first slice (landed, PR #288 → `2dd4ac6`):**
  implemented `uninitialized_uses`, a CFG-generic definite-assignment
  analysis (17th data-flow analysis) reporting uses with no reaching
  definition as `uninitialized_use` facts. Touch points:
  `core/src/dataflow.rs` (analysis + 7 unit tests),
  `core/src/fact_store.rs` (`Fact::UninitializedUse`, roundtrip test),
  `core/src/passes.rs` (`dataflow.uninitialized-uses`),
  `cli/src/dataflow.rs` (dispatch arm), `frontends/src/rust/cfg.rs`
  (`is_variable_use` `.`/`:` token-tree exclusions + frontend test).
  Docs: new `docs/decisions/uninitialized-use-analysis.md`, plus
  roadmap/project-status/analysis-engines/detection-capabilities/
  near-term-phase-2/capability-extensions updates. Verify suite green;
  CI green; squash-merged.

**What did you inspect?**
- `reaching_definitions` per-use `reaching` sets (empty ⇒ uninitialized
  on that path); all eight lowerings emit param entry-defs;
  `profiles.rs` (only `editor` narrows `ANALYSES` — new analysis runs
  in cli/ci/corpus/deep).
- Self-scan dogfooding: 333 → 188 findings after `.`/`:` exclusions;
  triaged residual classes below.

## Known issues found (candidate Round 2+ work)

Self-scan baseline for `uninitialized-uses`: ~188 findings / 80
workspace `.rs` files (142 definite + 46 possible), dominated by
**pre-existing lowering approximations**, not the analysis:

1. **`?`-containing destructuring `let`** (e.g.
   `let (b, p) = parse_partial(rest)?;` in `core/src/build/cargo.rs`
   ~line 1281): pattern identifiers are recorded as *uses* at the
   binding sites AND reaching-definitions reports "no reaching
   definition" for the real bindings — defs missing or not propagated
   through the `emit_with_try`/`try_split` continuation (undiagnosed
   which). Likely affects `dead-stores`/`unused-variables` precision
   too. Best next fix candidate — bounded, high value.
2. **Closures inside macro token trees**: `|p| p.display()` inside
   `vec![...]`/`json!{...}` is flat tokens — params bind nothing, body
   uses land on the enclosing function and collide with same-named
   outer bindings (name identity). Harder; probably document-only.
3. **Match-expression def propagation**: `let x = match ...` and
   match-arm pattern bindings can leave `possibly uninitialized`
   findings on initialized bindings (e.g. `is_null` in
   `core/src/dataflow.rs` ~3118, `caller` in `fact_store.rs` ~5714).

## What remains / next batch to select

- Fix lowering gap #1 (destructuring-let + `?`) — then re-measure the
  self-scan baseline; gaps #2/#3 may be document-only.
- Prior handoff queue still open: F2 remainder (ambiguous), D2
  remainder (large), D6 item-5 continuation, `strata-build-model/1`
  (was blocked on `core::build::project`, now exists — re-check).
- Capability catalog next items: see `docs/planning/capability-extensions.md`
  (X2+; X1 now marked Implemented).
- Cadence: this session completed 1 roadmap item — audit trigger is
  every 3–5 items, not yet fired. Decision record landed (required).

## Where to look

- Analysis: `core/src/dataflow.rs` (`uninitialized_uses`, `ANALYSES`),
  `core/src/fact_store.rs` (`Fact::UninitializedUse`),
  `cli/src/dataflow.rs` dispatch arm, `core/src/passes.rs`.
- Decision + limitations: `docs/decisions/uninitialized-use-analysis.md`.
- Suspect lowering code: `frontends/src/rust/cfg.rs` `gen_let` (~827),
  `emit_with_try`/`try_split` (~551-604), `pattern_defs`/`pattern_uses_of`
  (~1703-1720), `collect_pattern_uses` (~2419), `is_variable_use` (~2348).

## Uncertainty

- Whether the destructuring-let gap is missing defs vs defs emitted on
  a block that doesn't reach the use — needs a targeted CFG dump/test.
- Whether other languages' lowerings share the `?`-equivalent gap
  (Rust `?` is unique; Go `if err :=` and Python have different shapes).
- `uninitialized_use` is not yet a `dataflow_evidence` finding family —
  wiring it into concept predicates was not in this slice.
