# Decision: Dead fallthrough lowers into unreachable orphan blocks

**Status:** Accepted
**Date:** 2026-12-13

## Context and forces

The planted-bug eval harness (X36,
[`planted-bug-eval.md`](planted-bug-eval.md)) measured a coverage gap:
`unreachable-blocks` reported 0/3 — statements after `return`/`throw`/
`goto` (e.g. `return 1; let dead_var = 2;`) produced no findings.

Root cause was in the frontends, not the analysis. `unreachable_blocks`
detects blocks with no path from the entry, but lowering *dropped*
dead fallthrough entirely: Rust/Python `gen_seq` broke out of the
statement loop on `current.is_none()`; C/Go/Java/JS visited siblings
but `emit` discarded statements while `current` was `None`. Dead code
never reached the CFG, so no analysis could see it. The `unreachable_block`
fact also carried only `(function, block)` — no statement detail.

Forces:

- Post-terminator dead code is a real defect class worth reporting;
  the eval fixtures plant it deliberately.
- `goto`/labels complicate the picture: C and Go already revived
  goto-targeted labels in dead code (a `goto` edge makes the label
  block reachable — correct semantics that must be preserved).
- analyses that scan all blocks (`dead_stores`, `unused_variables`)
  would gain noise if dead code simply appeared in the graph.
- forward may/must analyses union/intersect predecessor `out` sets —
  fictitious edges *out of* dead blocks would leak dead definitions
  into live successors.

## Decision

- **Lower dead fallthrough instead of dropping it.** Each frontend's
  `gen_seq` resurrects `current` to a fresh predecessor-less block
  when a jump/return/throw killed the path, so remaining siblings
  lower normally into orphan blocks. Rust/Python `gen_seq` no longer
  break early. Constructs inside dead code lower fully (a dead `if`
  produces orphan subgraphs), giving complete coverage rather than
  only straight-line tails.
- **Prune fictitious edges after lowering.**
  `core::dataflow::prune_unreachable_edges` clears successor edges
  (and `BranchGuard`s) leaving blocks unreachable from the entry —
  dead `break`/`continue`/`goto`/label-revival edges cannot execute,
  and leaving them would let dead defs pollute
  `reaching_definitions`/`available_variables`/taint of live
  successors. Every frontend funnel (`function_graphs*`,
  `graphs_with_variant_fn`, js/ts `graphs_for`) calls it before
  returning graphs.
- **`UnreachableBlock`/`unreachable_block` facts carry `variables`.**
  Sorted deduplicated use/def names of the dead block's statements,
  so findings identify *what* is dead (`cs_after`) not just where.
  Additive schema change; old stores deserialize with an empty list.
- **Analysis scope split:** `dead_stores` and `unused_variables` now
  iterate reachable blocks only — dead code's stores/bindings are
  owned by `unreachable_blocks`, not double-reported. Taint,
  uninitialized-uses, const-prop, effect-analysis, and interprocedural
  summaries already excluded unreachable blocks and are unchanged.

## Consequences

- Planted-bug eval recall reaches **22/22 (100%)**; the three
  `unreachable-blocks` expectations (`rs_after`, `ps_after`,
  `cs_after`) hit.
- CFGs grow for functions with dead code (orphan blocks + their
  internal structure); corpus block-count metrics shift slightly on
  such inputs.
- `goto` revival still works: a goto-targeted label in dead code is
  reachable via the goto edge, so its statements are *not* reported —
  matching language semantics.
- Residual: statements emitted while `current` is `None` *outside*
  `gen_seq` iteration (mid-construct dead paths that bypass sequence
  lowering) may still drop; no known frontend path does this today.
