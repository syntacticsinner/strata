# Decision: Uncaught-Propagation Exit Annotations (X9 follow-on to AUDIT-DF-010)

- **Status:** Accepted — implemented 2026-12-17
- **Date:** 2026-12-17

## Context and forces

The `error-path` analysis
([`error-path-analysis.md`](error-path-analysis.md)) classifies each
`FunctionGraph::error_edges` entry with `reaches_exit` — "the error
propagates out of the function uncaught". The 2026-12-17 refinement
(AUDIT-DF-010) restricted the sink search to the error-only region,
which fixed the dominant false positive (a handler that merges back
into normal flow). One approximation remained, documented in the
revisit note: **a handler ending in `return` or falling off the
function still reports `reaches_exit = true`**, because the CFG
cannot distinguish a normal return from an uncaught `raise`/`throw`
— both kill the path (`self.current = None`) and leave a successor-
less block.

`except: return default` / `catch (e) { return null; }` are common
idioms, so the residual mislabels a meaningful share of handled
exceptions as propagating — the exact distinction X9 exists to make.
The capability row already deferred "uncaught-propagation exits";
this record covers that slice.

## Decision

Add a sibling block-level annotation,
`FunctionGraph::propagation_exits: BTreeSet<usize>`, recording blocks
where an *uncaught propagating* exit terminates — the point where
the error leaves the function:

- **Rust:** the shared `?`/panic/`unwrap`/`assert` exit block
  (already a dedicated dead-end — marking it is a one-line lift of
  `CfgBuilder::exit_block`).
- **Python:** the live block at a `raise_statement` that kills the
  path (after `run_finally_exits`, so a `raise` inside `try`/`finally`
  marks the post-finally exit point when one exists).
- **Java/JS+TS/C+C++:** the live block at a `throw_statement` that
  kills the path (the `c::cfg` lowering is shared by the C and C++
  frontends; C never produces `throw` nodes).

`return`/`break`/`continue`/end-of-function fallthrough are *not*
propagation exits. `#[serde(default, skip_serializing_if)]` keeps
older payloads deserializable; `CACHE_FORMAT_VERSION` bumps 8 → 9
because cached graphs lack the annotation and analyses read it.

`error_path_analysis::reaches_exit` becomes: `to` is a recorded
propagation exit, **or** a propagation exit is reachable from `to`
through blocks no all-normal path reaches (the error-only region).
Sink-ness is no longer the test — propagation exits are the test.
Blocks are marked unconditionally at the killing statement; the
consumer's error-only gate is what excludes propagating sites that
are also normally reachable (e.g. a `raise` inside a `try` body
caught by a sibling `except` — normal flow reaches it, so it cannot
be counted for an error edge).

## Alternatives considered

- **Consumer-only heuristic (current state):** keep sink-reachability
  inside the error-only region and document the `return`-in-handler
  false positive. Rejected as the end state — the FP rate on real
  code (`except: return …`) is high enough to keep misleading facts;
  retained only as the pre-annotation fallback semantics this slice
  replaces.
- **Edge kinds (`ErrorEdgeKind::Propagates`/`Caught`):** tag each
  error edge with its propagation semantics. Rejected — kinds
  describe the *edge*, but `reaches_exit` asks about the
  *destination region*; a catch edge's propagation depends on what
  the handler does, which kinds cannot express without the exit
  markers anyway.
- **Route uncaught `raise`/`throw` to a dedicated exit block**
  (Rust's `exit_block` pattern) instead of a marker set: rejected —
  it would add CFG edges/successors for frontends whose lowering
  deliberately kills paths, perturbing every successor-based
  analysis; a side annotation leaves the CFG untouched, matching the
  `error_edges`/`branches`/`inductions` precedent.
- **Model propagation through `finally`:** a `raise` inside
  `try`/`finally` propagates *after* the finally runs. Deferred —
  path-sensitive (the finally block is shared by normal and
  exceptional paths); the marker records the raise site, and the
  consumer's error-only gate keeps the approximation conservative.

## Consequences and trade-offs

- **Positive:** `reaches_exit` becomes truthful for the canonical
  shapes — `except: pass`/`continue`/merge → false,
  `except: raise`/`throw` → true, `except: return` → false (the
  AUDIT-DF-010 residual closed). No fact-shape or CLI change; the
  `error_path` fact payload is unchanged.
- **Negative:** marking is per-language best-effort — implicit
  exceptions (a call that raises inside a handler) remain unmodeled,
  consistent with the existing any-statement-may-throw
  approximation; `finally` propagation is approximate; a frontend
  that emits `error_edges` without marking exits silently reports
  `reaches_exit = false` (mitigated by updating all five producers
  in the same change + cache bump).
- **Trade-off:** one more `FunctionGraph` annotation to keep in
  sync across eight lowerings (only the five `error_edges`
  producers populate it).

## Evidence

- `core/src/dataflow.rs` — `FunctionGraph::propagation_exits`,
  `error_path_analysis` sink→propagation-exit test,
  `error_path_*` tests
- `core/src/cache.rs` — `CACHE_FORMAT_VERSION` 8 → 9
- `frontends/src/rust/cfg.rs` — `exit_block` lifted into
  `propagation_exits` at graph construction (×3 builders)
- `frontends/src/python/cfg.rs` — `raise_statement` arm marks the
  post-`run_finally_exits` live block
- `frontends/src/{java,js}/cfg.rs`, `frontends/src/c/cfg.rs`
  (shared C/C++ lowering) — `throw_statement` arms mark the live
  block
- `docs/audits/2026-12-17-prs353-363-batch-audit.md` — AUDIT-DF-010
- `docs/decisions/error-path-analysis.md` — revisit note this
  resolves

## Assumptions and revisit conditions

- Assumes "the live block at the killing `raise`/`throw`/`?`-exit"
  is a stable propagation point across the lowering's finally/join
  machinery; revisit if a frontend gains path-sensitive finally
  exits that move the propagation point off the marked block.
- Revisit when: implicit-exception modeling lands (call sites that
  may raise would need propagation exits too); a consumer needs
  per-exit *kind* (panic vs raise vs `?`) rather than a boolean;
  `error-only uses`/`error-only taint` consumers land and want the
  propagation set for sink filtering.
