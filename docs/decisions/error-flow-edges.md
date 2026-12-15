# Error/exception-flow CFG edge annotations

- **Status:** Accepted — implemented 2026-12-14; producer coverage
  extended 2026-12-15 (Python/Java/JS+TS/C+C++ catch-handler edges,
  Rust diverging-macro exits, Rust panic-method may-edges)
- **Date:** 2026-12-14

## Context and forces

Capability X9 (`docs/planning/capability-extensions.md`) calls for
error/exception-flow edges — `?`, Go `error` returns, Java checked
exceptions, JS `throw` — so analyses can distinguish "this path
succeeds" from "this path propagates an error". The CFG successor
lists are deliberately untyped (`BasicBlock::successors:
Vec<usize>`), and the existing `BranchGuard` annotation already
proved the parallel-annotation pattern works for conditional edges
(roadmap 2.2, `docs/decisions/branch-guards.md`).

Per-language reality (inspected 2026-12-14):

- **Rust:** `?` (`try_expression`) already splits the live path —
  the current block edges to a shared dead-end exit block and a
  success continuation (`frontends/src/rust/cfg.rs::try_split`).
  `try {}` blocks are unstable and unmodeled; panics/`unwrap` are
  not modeled.
- **C/C++:** `try_statement`/`catch_clause`/`throw_statement` are
  lowered (approximations noted in each module header).
- **Java:** `try`/`catch`/`finally` approximated — every try-body
  block can reach each catch handler; exceptions inside
  catch/finally bodies are not modeled.
- **JS/TS:** `try`/`catch`/`finally` approximated at block
  granularity; `throw_statement` handled.
- **Python:** `try`/`except`/`else`/`finally` approximated at block
  granularity; `raise` and `finally`-on-exit modeled.
- **Go:** no exceptional edges exist — errors are values checked
  with `if err != nil`, ordinary conditional branches. Error-flow
  for Go is idiom recognition, not CFG structure.

## Decision

Record error-path edges as a **parallel edge annotation** on
`FunctionGraph`, mirroring `BranchGuard`:

```rust
pub struct ErrorEdge { pub from: usize, pub to: usize }
// FunctionGraph::error_edges: Vec<ErrorEdge>
```

- Successor lists stay `Vec<usize>` — no existing analysis,
  serialization, or consumer changes shape.
- `#[serde(default, skip_serializing_if = "Vec::is_empty")]`
  keeps cached/serialized graphs from older payloads valid.
- Each frontend populates the field incrementally; an edge is
  recorded only where the lowering *knows* the destination is the
  failure path (Rust `?` → shared exit block is the first
  producer). ~~Approximate catch-handler reachability (Java/JS/
  Python "every try block reaches every handler") is **not**
  recorded as error edges in this slice~~ — **amended 2026-12-15:**
  catch-handler entries only execute via exception, so every edge
  into a handler entry *is* error flow even under the
  any-statement-may-throw approximation; the edges were tagged as
  they already existed (no `successors` change). Producer coverage
  now: Rust `?`→exit and diverging macros (`panic!`/`todo!`/
  `unimplemented!`/`unreachable!` → exit block, path killed),
  Python try-body→handler, Java try-body→catch and
  try-body→finally(exception), JS/TS try-exit→catch, C/C++
  try-region→catch-entry. Rust diverging macros (`panic!`/`todo!`/
  `unimplemented!`/`unreachable!` → exit block, path killed) and
  panic-method calls (`.unwrap()`/`.expect()`/`.unwrap_err()`/
  `.expect_err()` → exit block, success path continues — may-panic
  over-approximation, variant-state suppression deferred) and
  `assert!`/`assert_eq!`/`assert_ne!`/`debug_assert!`-family macros
  (conditional panic → exit block, path continues) are also
  producers. Go records none (value-based errors — idiom
  recognition needs a non-CFG mechanism).
- No consumer lands in this slice; the field exists so a future
  error-path analysis (uncaught-error reachability, error-only
  taint, X12-adjacent `Result`/`Option` reasoning) has structured
  input instead of re-deriving edges per frontend.

## Alternatives considered

- **Typed successor edges (`Vec<(usize, EdgeKind)>`):** Pros —
  single source of truth, impossible to disagree with `successors`.
  Cons — touches every analysis, cache payload, and frontend;
  `EdgeKind` needs a taxonomy (normal/branch/error/finally) that
  most edges would carry as `Normal`; large blast radius for a
  first probe.
- **Separate `error_graph` per function:** Pros — clean separation.
  Cons — duplicates blocks/statements; join semantics between the
  two graphs are ill-defined.
- **Facts-only approach (emit `error_edge` facts at analyze time):**
  Pros — no `FunctionGraph` shape change. Cons — loses the
  per-function locality analyses need; re-derives what the lowering
  already knows.

## Consequences and trade-offs

- **Positive:** minimal, additive, serde-compatible; Rust `?`
  error paths are now machine-identifiable; the per-language survey
  above scopes the remaining eight-lowering work.
- **Negative:** the annotation can drift from `successors` if a
  lowering records an edge it didn't emit (or vice versa) —
  mitigated by recording at the same site that emits the edge
  (`try_split`); no validator yet.
- **Trade-off:** ~~approximate catch edges (Java/JS/Python/C/C++)
  stay untagged until a consumer defines what "error edge" means
  under over-approximation~~ — resolved 2026-12-15: handler-entry
  edges are unambiguously error flow; over-approximation lives in
  *which* try blocks may throw, not in the edge kind.

## Evidence

- `core/src/dataflow.rs` — `ErrorEdge`, `FunctionGraph::error_edges`
- `frontends/src/rust/cfg.rs` — `try_split` records `ErrorEdge`;
  `diverging_macro_exit` records panic-family exits;
  `panic_method_edges` records `.unwrap()`/`.expect()` may-panic
  edges; `panic_macro_edge` records `assert!`-family conditional
  panics; regression tests `try_operator_records_error_edge`,
  `no_try_means_no_error_edges`,
  `diverging_macros_record_error_edges`,
  `conditional_panics_record_error_edges_but_continue`,
  `panic_methods_record_error_edges`
- `frontends/src/{python,java,js,c}/cfg.rs` (+ `cpp`/`ts` via
  shared lowerings) — `edge_error` tags catch-handler edges;
  per-frontend `*_records_error_edges` tests
- `docs/planning/capability-extensions.md` — X9 row

## Assumptions and revisit conditions

- Assumes analyses will consume error edges as *annotations*, not
  as a replacement CFG.
- Revisit when: a second frontend populates the field (validate the
  shape generalizes); an error-path consumer lands (may want edge
  kinds — e.g. `?`-propagation vs `throw`-to-catch vs
  panic-unwind); or Go error-idiom recognition is attempted (likely
  needs a different mechanism than CFG edges).
