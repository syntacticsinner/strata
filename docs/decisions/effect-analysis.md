# Decision: Vocabulary-Based Effect Summaries (First 2D/D6 Item-5 Slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Roadmap 2D/D6 item 5 calls for resource/effect summaries — I/O,
allocation, locks, state changes — as the substrate for lifecycle
findings ("acquired but never released on path P") and effect-aware
reasoning. Constraints:

- `CallRecord`s (callee text, method flag, receiver, args, position)
  are already populated by all eight CFG lowerings, giving a uniform
  call-site substrate.
- `interprocedural_summaries` established the file-local,
  context-insensitive summary pattern: resolution by exact
  entity-label then unique-leaf match, union fixpoint over the
  function set, `function_summary` facts.
- A full effect system (LT2 resource model: may/must effect sets per
  function including state mutation, path sensitivity, points-to)
  is far beyond a first slice; name-table classification is the
  cheap honest approximation.
- Results must carry provenance, stated assumptions, and explicit
  limitations.

## Decision

`core::dataflow` gains `effect_analysis`, a file-scope,
context-insensitive summary over a file's `FunctionGraph` set:

- **Effect kinds.** Three categories: `Io` (console/standard
  streams, file/directory, network, process, environment, logging,
  database/command-execution entry points), `Allocation` (recognized
  allocator entry points), and `Lock` (lock/synchronization
  acquisition, release, blocking waits). State-mutation effects are
  deliberately excluded — nearly every definition is a state change
  and meaningful classification needs the LT2 effect model.
- **Vocabulary.** Per-language name tables (`V_RUST`, `V_PY`,
  `V_GO`, `V_C` + `V_CPP`, `V_JS` shared by `js`/`ts`, `V_JAVA`)
  classify callee text. Entries ending in `::`/`.` are literal path
  prefixes; other entries match whole trailing `::`/`.`-separated
  segments (so `read` matches `read(...)`, `x.read()`, and
  `std::fs::read` only via the `std::fs::` prefix or leaf rules —
  segment-boundary matching prevents `spread`/`thread` false hits).
  When a method call's receiver summarizes to a plain variable, the
  joined `recv.callee` form is matched too, recovering qualified
  names for lowerings that record only the method name (Java
  `Files.readAllBytes`). A callee may carry several kinds (`asprintf`
  is both I/O and allocation).
- **Direct effects.** Each graph's direct set is the union of
  vocabulary kinds over its `CallRecord`s in reachable blocks;
  matched sites are recorded (bounded at 32 per function with a
  `sites_truncated` flag) as `EffectSite { callee, kinds, pos }`.
- **Propagation.** Resolved same-scope callees contribute their
  effect sets to callers, iterated to a fixpoint — call chains and
  recursion join correctly. Resolution reuses the summary tables'
  semantics (exact label, then unique-leaf; ambiguous propagates
  nowhere). Deferred contexts (closures/lambdas) get their own
  summaries but are never resolution targets. External callees
  contribute vocabulary kinds only.
- **Results.** `FunctionEffects { function, entity, deferred,
  effects, direct, sites, sites_truncated, propagated_from }`
  summaries persist as `function_effects` facts
  (`strata dataflow --analysis effect-analysis`), registered as
  `dataflow.effect-analysis` at `PassScope::File` /
  `Precision::InterproceduralFlow`. The fact family is informational
  (like `function_summary`), not a `dataflow_evidence` finding
  family.

## Alternatives considered

- **Full LT2 effect model now:** precise resource/state tracking but
  requires points-to/escape machinery that does not exist; rejected
  as disproportionate for the first slice — the vocabulary tables are
  designed to be replaced incrementally.
- **Per-language hardcoded analysis functions** instead of data
  tables: less uniform, harder to extend and audit; tables keep the
  classification inspectable and per-language differences explicit.
- **Interprocedural effects via the call graph** (cross-file): the
  fact store already has `call_edge`s, but file-local scope matches
  `interprocedural_summaries` and keeps the slice reviewable;
  cross-file composition is follow-up work.
- **Including state-mutation kinds:** rejected — field/element
  stores are everywhere and indistinguishable from pure computation
  at name granularity; a `State` kind would be noise without the LT2
  model.

## Consequences

- `strata dataflow --analysis effect-analysis`, `function_effects`
  facts, the `dataflow.effect-analysis` pass, and the
  `effect-analysis` entry in `ANALYSES` are additive; `cli`/`ci`/
  `corpus`/`deep` profiles pick it up automatically while `editor`
  stays on the fast intraprocedural subset.
- Precision is a name-table heuristic: dynamic dispatch, function
  pointers, macros, operators, and unrecorded constructs contribute
  nothing; common-name collisions are bounded by segment matching
  but not eliminated (documented per-language gaps — e.g. Java
  `String.join`/`Map.get` are excluded from the vocabulary for this
  reason, `RwLock::read`/`write` guards are indistinguishable from
  I/O `read`/`write`).
- Effects are may-analysis unions: a function's set over-approximates
  (any path may execute any classified call). Absence of an effect
  kind is not proof of purity.
- Known limits: file-local resolution only, context-insensitive,
  no state-mutation classification, vocabulary coverage is
  stdlib-flavored and extensible but incomplete for third-party APIs.

## Last updated

2026-12-12
