# Decision: Rust `?` Operator Lowers to Early-Exit CFG Edges

**Status:** Accepted
**Date:** 2026-12-07

## Context and forces

Roadmap 2.2 tracks closing documented CFG-lowering gaps. The Rust
frontend (`frontends::rust::cfg`) records "`?` is treated as
transparent (early-return edge ignored)" as a known limitation: `expr?`
lowers like `expr`, so the CFG has no edge representing the
error/`None` early return from the enclosing function.

The gap matters for structural fidelity: a consumer inspecting the
graph cannot distinguish "this statement may exit the function" from
ordinary fallthrough, and future analyses that care about exit state
(live variables at return, paths reaching function exit, divergence)
would need the edges retrofitted.

The constraint: `core::dataflow::FunctionGraph` has no exit/sink node
today — blocks with no successors simply end paths (`return`,
`break`-to-nowhere, end of body). Adding a first-class `exit` field
would touch all four frontends and every literal `FunctionGraph`
construction in tests, for no current consumer.

## Decision

Model each `?` site as a split in `frontends::rust::cfg`'s
`CfgBuilder`:

- A lazily created, per-function **dead-end exit block** (no
  statements, no successors) is shared by all `?` sites in one
  function/closure graph. It represents "the function returns early".
- When a lowered expression subtree contains a `try_expression`, the
  statement's uses are emitted into the current block, which gains
  edges to the exit block and to a fresh continuation block; the
  statement's definitions (if any) land in the continuation, so they
  are only visible on the success path. This applies to `let`
  bindings, assignments, expression/tail statements, `if`/`while`
  conditions (incl. `let` conditions), `match` scrutinees and arm
  guards, `for` iterators, and `let ... else` values.
- Subtrees that lower to separate graphs are excluded from the scan —
  `?` inside a `closure_expression`, `async_block`,
  `async_closure_expression`, or nested item returns from *that*
  function, not the enclosing one.

No `FunctionGraph` schema change: the exit block is an ordinary block.
For all six existing analyses this is output-neutral — the exit block
has no uses or defs, dead-end blocks contribute nothing to
reaching-definitions/liveness/dead-store/use-def results, and empty
per-block results are already filtered before facts are stored. The
change is structural groundwork plus honest CFG shape.

## Alternatives considered

- **First-class `FunctionGraph::exit` node with `return`/`?`/diverging
  edges:** rejected for now — no analysis consumes exit state, and the
  schema change touches every frontend and test literal. Revisit when
  an analysis needs "definitions live at function exit" (e.g.,
  return-value liveness).
- **Expression-level CFG for `?`:** rejected — `?` can appear anywhere
  inside an expression (`foo(bar()?)`), and a faithful model needs
  expression-level CFG generation, the same larger work item as C
  ternary/`&&`/`||` short-circuit branching. The statement-level split
  is the documented approximation consistent with the rest of the
  frontend.
- **Keep `?` transparent:** rejected — the limitation is documented
  and the fix is small; leaving it means every future exit-sensitive
  analysis inherits the gap.

## Consequences and trade-offs

- Positive: the CFG records early returns; `?` inside value-position
  control-flow expressions (`let x = if c { a? } else { b }`) now
  produces an exit edge even though arm internals remain
  straight-line; per-block fact block indices may shift where `?`
  sites exist (block ids are graph-local, not persisted semantics).
- Negative: `?` inside macro token trees is undetectable
  (tree-sitter leaves `token_tree` contents unparsed, so `?` there is
  an anonymous token, not a `try_expression` node) — `println!("{}",
  foo()?)` stays transparent. `?` inside `return`/`break`/`continue`
  operands is also left transparent: its early return coincides with
  a path that already dies. Multiple `?` operators in one expression
  collapse to a single exit edge (they share the destination).
- The exit block can appear in `available_variables`/
  `available_definitions` per-block facts when predecessor out-sets
  agree — semantically "variables available at the `?`-induced
  return", truthful but potentially surprising; acceptable noise.

## Evidence or research links

- Roadmap: [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) §2.2
- Prior handoff flagging the gap:
  [`../reports/handoff-2026-12-07-python-cfg-try-class.md`](../reports/handoff-2026-12-07-python-cfg-try-class.md)
- Module docs: `frontends/src/rust/cfg.rs` (supported subset /
  assumptions)

## Assumptions and conditions

- Assumes tree-sitter-rust names the `expr?` node `try_expression`
  (verified against grammar 0.24 via tests).
- Assumes statement-level granularity remains acceptable until
  expression-level CFG generation lands (shared with the C
  short-circuit-expression gap).
