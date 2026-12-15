# Detection Capabilities

This document catalogs which classes of mistakes, errors, and critical
conditions Strata can currently find and explain, and which are planned.
It is the user-facing companion to [`analysis-engines.md`](analysis-engines.md)
(which describes the engines) — this document is organized by *what is
detected*, not by *how*.

**Status labels:** **Implemented** = shipped and exercised on all eight
CFG-lowering languages unless noted; **Partial** = shipped with documented
subset/precision limits; **Proposed** = planned in roadmap/planning docs,
not implemented.

## Reading the catalog

Strata's posture is evidence-first ([`../decisions/evidence-first.md`](../decisions/evidence-first.md)):

- Findings are facts with provenance (source, producer, variant,
  certainty, assumptions), not binary verdicts. "Could not determine"
  is never reported as "does not happen."
- Most analysis findings are *may*- or *must*-analysis results over
  name-based variable identity and documented CFG subsets — precision
  limits are recorded in `*_CFG_ASSUMPTIONS` provenance and pass
  `limitations`, not hidden.
- Findings explain themselves: `strata dataflow`/`concepts`/`query`
  outputs carry evidence chains; `strata-result/1` envelopes surface
  `limitations`; `derived_from` links connect derived facts to premises.

## Implemented: syntax and structural errors

| What is found | Mechanism | Output |
|---|---|---|
| Syntax errors / unparseable regions | tree-sitter `ERROR` nodes, all eight frontends | `diagnostic` facts (`parse_error`), `strata diagnostics`, `<lang>.parse_error` semantic extensions |
| Missing tokens the parser recovered around | tree-sitter `is_missing` nodes | `diagnostic` facts (`missing_token`, severity warning) |
| Recognized-but-unmodeled constructs | per-frontend unsupported-construct reporting (e.g. C++ `#include_next`) | `diagnostic` facts (`unsupported_construct`, severity info) |
| Build-manifest problems | build-model parsers + `strata analyze` build-model pass | `diagnostic` facts (producer `build-model`): manifest parse issues, Cargo unused `[patch]` entries, unmatched workspace members/modules |

Severity vocabulary: `error` / `warning` / `info` / `unknown`
([`../decisions/diagnostics-model.md`](../decisions/diagnostics-model.md)).

## Implemented: dead and suspicious code (intraprocedural CFG analyses)

All run per function over the eight language CFG lowerings; results
persist as facts via `strata dataflow --db` and feed concept
`dataflow_evidence` predicates.

| Defect class | Analysis | Fact | Confidence shape |
|---|---|---|---|
| Store overwritten before any read on every path | `dead-stores` (from liveness) | `dead_store` | must-analysis — reported only when dead on *all* paths |
| Binding never read (incl. parameters) | `unused-variables` | `unused_variable` | must-analysis; `_`-prefixed/`self`/variant-pattern noise suppressed |
| CFG block unreachable from entry | `unreachable-blocks` | `unreachable_block` | reachability; empty structural join blocks suppressed; dead fallthrough (`return`/`throw`/`goto`) lowers into orphan blocks so post-terminator dead code is reported with its `variables` ([`../decisions/dead-code-lowering.md`](../decisions/dead-code-lowering.md)) |
| Branch whose guard is provably constant | `branch-pruning` | `dead_branch` | constant propagation first, interval analysis retry |
| Recomputed available expression (CSE candidate) | `available-expressions` | `available_expressions` + `expr_uses` | must-analysis; perf hint, not a defect |

Known noise sources (documented, partially mitigated): closure-capture
under-recording was fixed across all eight lowerings
(AUDIT-SELF-002); Rust trait-method/type-position uses remain open
(AUDIT-SELF-003 remainder); name-based variable identity can conflate
same-named bindings in different scopes.

## Implemented: value and range reasoning

| Capability | Analysis | Fact | What it supports finding |
|---|---|---|---|
| Single-known-constant uses | `constant-propagation` | `constant_propagation` | Provably constant conditions/operands; feeds branch pruning |
| Context-insensitive param/return constants | `interprocedural-summaries` | `function_summary` | Cross-function constant flow within a file's resolved call graph; seeds `constant_propagation_interprocedural` under `deep`/`corpus` profiles |
| Integer interval bounds per use | `interval-analysis` | `interval_bound` | Range evidence (`x ∈ [0, 10]`); per-edge guard strengthening proves infeasible edges; feeds branch pruning |

Interval analysis does **not** yet flag overflow, division-by-zero, or
out-of-bounds as findings — it produces bound facts that future rules
can consume. Widening is one-shot (no narrowing); `!=` and
non-comparison guards do not refine; loop bounds are typically
`[init, ∞)`.

## Implemented: null/absence reasoning (first slice)

| Defect class | Analysis | Fact | Limits |
|---|---|---|---|
| Use of a variable definitely null on every reaching path | `null-analysis` | `null_use` | Must-analysis over null-ish literals (`ConstValue::Null`/`Undefined` — `None`/`null`/`undefined`/`nil`/`NULL`/`nullptr`/`null_literal` per language); `call_context` sink attribution like taint |
| Use of a variable that may be null on some reaching path | `maybe-null-analysis` | `null_use` (`analysis="maybe-null-analysis"`) | May-analysis over the same literal sources reporting the join cases `null-analysis` discards; disjoint from definite-null uses |
| Use of a variable definitely `Option::None` on every reaching path (Rust) | `option-none-analysis` | `none_use` | Must-analysis over `DefValue::Variant` `Option::None` bindings; `call_context` sink attribution surfaces `.unwrap()`/`.expect()` receivers |
| Use of a variable that may be `Option::None` on some reaching path (Rust) | `maybe-option-none-analysis` | `none_use` (`analysis="maybe-option-none-analysis"`) | May-analysis reporting the join cases `option-none-analysis` discards; disjoint from definite-none uses |
| Use of a variable definitely `Result::Err` on every reaching path (Rust) | `result-err-analysis` | `err_use` | Must-analysis over `DefValue::Variant` `Result::Err` bindings; `call_context` sink attribution surfaces `.unwrap()` receivers |
| Use of a variable that may be `Result::Err` on some reaching path (Rust) | `maybe-result-err-analysis` | `err_use` (`analysis="maybe-result-err-analysis"`) | May-analysis reporting the join cases `result-err-analysis` discards; disjoint from definite-err uses |

Out of scope today: `Option`/`Result` payload reasoning, user
enums and other variant types, TS/JS union extraction,
interprocedural `Option`/`Result` return sources,
null-vs-undefined distinction, field/element nullness. Rust
`match`/`if let`/`while let`/`let ... else` patterns narrow the
scrutinee's variant inside arm/body/continuation blocks via
`FunctionGraph::variant_refinements` (tracked
`None`/`Some`/`Ok`/`Err` constructors on plain-identifier
scrutinees only), and payload-total `if let .. else` conditions
pin the complement variant on the else entry.

## Implemented: initialization reasoning (first slice)

| Defect class | Analysis | Fact | Limits |
|---|---|---|---|
| Use of a binding with no reaching definition on some path | `uninitialized-uses` | `uninitialized_use` | May-analysis over `reaching_definitions`: `uninitialized` (no path carries a def) vs `possibly uninitialized` (some paths do); only names defined in the function are reported; CFG-generic across all eight languages; C/C++/Java bare declarations (`int x;`) lower to `uninitialized`-marked defs excluded from assignment semantics (2026-12-13 amendment); residual false positives from documented approximations (macro token-tree bindings, `::`-path-head type-namespace uses vs same-named locals, flat-mode inner `let`s — see [`../decisions/uninitialized-use-analysis.md`](../decisions/uninitialized-use-analysis.md); self-scan baseline 333→160 findings after 2026-12-12 lowering fixes) |

## Implemented: taint-style provenance (documented subset)

| Capability | Analysis | Fact | Limits |
|---|---|---|---|
| Uses depending on unmodeled definitions (call results, parameters, unsummarized RHS) | `taint-analysis` | `tainted_use` | Every `value: None` def is an independent source; bounded (16) position-ordered source sets; `call_context` callee attribution populated by all eight lowerings |

This reports "depends on input the analysis cannot see" — coverage and
uncertainty evidence, **not** vulnerability findings. No source/sink
name tables, sanitizers, field/index tracking, or interprocedural
flow yet ([`../decisions/taint-analysis.md`](../decisions/taint-analysis.md)).

## Implemented: call-effect classification (first slice)

| Capability | Analysis | Fact | Limits |
|---|---|---|---|
| Per-function I/O, allocation, and lock/synchronization call effects | `effect-analysis` | `function_effects` | File-local, context-insensitive; per-language callee-name vocabularies (heuristic — same-named callees can false-positive); state-mutation effects unclassified; informational fact, not a `dataflow_evidence` finding family |

Decisions: [`../decisions/effect-analysis.md`](../decisions/effect-analysis.md).

## Implemented: architecture, change, and ecosystem findings

| What is found/explained | Mechanism | Output |
|---|---|---|
| Entity role/architecture classifications with evidence | concept engine (`data-transformer` builtin + TOML `--definitions`/`[concepts] paths`) | `concept_classification` facts (match/candidate/rejected + evidence) |
| Human verdicts disagreeing with inferred ones | `concept_override` facts consumed by `concepts --db`/`query --db` | dispute notes in evidence |
| Analysis findings as concept evidence | `dataflow_evidence` predicate (vocabulary v4) | concepts can require/forbid entities with dead stores, tainted uses, etc. |
| Semantic changes between revisions | `strata diff` + `SemanticSnapshot` | added/removed/modified entities, build-model domain diffs |
| Unresolved call targets | call-graph unresolved sites | `call_edge` resolved/unresolved + `call_candidate` facts — explicit "could not resolve" evidence rather than guesses |
| Language/toolchain versions and capabilities | `core::versions` + capabilities KB | `language_version`/`language_capability` facts (9 build systems + 8 languages) |
| Dependency versions from lockfiles/manifests | `core::deps` | `dependency_version` facts |
| Configuration-variant conflicts | `Variant` atoms + `variant_contains` predicate | `*:unsatisfiable` variant atoms (e.g. `go:build:unsatisfiable`, `c:if:unsatisfiable`, `cfg:unsatisfiable`) |
| Generated code | header markers + `[scan] generated_dirs` | `FileEntry::generated` → `EntityProfile.generated` |

## Implemented: explanations of what could NOT be analyzed

| Mechanism | Output |
|---|---|
| Per-language `*_CFG_ASSUMPTIONS` / pass `limitations` provenance | fact provenance `assumptions`; `strata-result/1` `limitations` |
| `diagnostic` facts with `unknown` severity/kind | `strata diagnostics` |
| Unresolved call edges/candidates | call-graph outputs |
| Bounded/truncated result sets | `truncated` flags (taint sources, pagination `page` metadata) |

The diagnostics v2 proposal ([`../decisions/diagnostics-model.md`](../decisions/diagnostics-model.md),
Proposed) adds stable `rule_id`s, `evidence` refs, per-scope
`CoverageGap` diagnostics, and a `coverage` query — turning "what we
skipped" into a first-class, queryable answer.

## Proposed: near-term analysis roadmap (2D/D6 order)

Per [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md) §2D
and [`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md):

1. **Resource/effect summaries** (D6 item 5, in progress): the
   file-local `effect-analysis` first slice landed 2026-12-12
   (Io/Allocation/Lock classification, `function_effects` facts);
   remaining: cross-file propagation, state-mutation effects, and
   lifecycle/leak findings like "acquired but never released on path P"
   and effect-aware reasoning.
2. **Bounded symbolic execution** (D6 item 6): path-condition
   feasibility for user-selected questions — unreachable-path and
   constraint-violation findings with explicit bounds.
3. **Deeper taint**: per-language source/sink vocabularies,
   sanitizers, then interprocedural taint summaries (the deferred
   D4 alternative).
4. **Richer abstract interpretation**: sign/bitvector domains,
   narrowing iterations, `!=` refinement, path-sensitive joins —
   the substrate for overflow, division-by-zero, and range-violation
   findings.
5. **Context/path sensitivity** via the `editor`/`cli`/`ci`/`corpus`/
   `deep` profiles ([`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md) §1;
   `core::profiles` first slice landed).
6. **Maybe-null / optional-value reasoning** and Rust `Option` —
   the literal-source maybe-null slice landed as `maybe-null-analysis`
   (X11 first slice); call/parameter/`Option`-return sources remain.
7. **Scoped variable identity** (replaces name-based `VariableId`) —
   prerequisite precision fix for all of the above.

## Proposed: engine portfolio beyond data-flow

[`analysis-engines.md`](analysis-engines.md) lists the longer-horizon
engines, all gated behind the evidence substrate:

- **Model checking / protocol analysis** — state-transition and
  invariant checking over explicit finite models.
- **Theorem proving / formal verification** — small critical
  algorithms, module-boundary invariants; UI must distinguish proof
  from inference.
- **Statistical ranking** — prioritization/anomaly detection only;
  never the sole basis for a diagnostic.
- **Declarative rule layer** — evaluation candidate per
  [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md)
  (CodeQL/Joern/Semgrep prior art).

## Proposed: finding classes from planning/dreaming directions

These are cataloged in
[`../planning/project-dreaming-synthesis.md`](../planning/project-dreaming-synthesis.md)
and [`../planning/long-term-vision.md`](../planning/long-term-vision.md);
none are committed roadmap items:

- **Bug/risk triage** — prioritize findings with provenance and
  uncertainty (candidate product wedge).
- **Semantic merge-conflict detection** (P3) — fact-level merge
  preview; external evidence shows modest precision/recall today.
- **Test rot / zombie tests** (S2) — test-intent facts.
- **Hidden coupling / silent semantic violations** (S3) — cross-boundary
  interaction failures; static facts alone may not suffice.
- **Workaround archaeology** (S4 — comment-fact first slice landed as
  capability X18: `comment` facts + `strata workarounds`), **breakage
  surface** (P2), **spec-anchored drift** (G4) — longitudinal/
  change-safety findings.
- **"Why-does-this-fail" explainer** — connect build failures, analysis
  findings, and runtime traces back to causes (long-term vision).
- **Contract inference and verification** at module/service boundaries.

## Hard limits (what Strata will not claim)

- No type-aware resolution yet — receiver calls, generics erasure,
  `this`/inner-class capture, ADL, function pointers stay unresolved
  and are *recorded as unresolved*, not guessed.
- No ownership/borrow checking, no uninitialized-variable analysis,
  no use-after-free, no integer-overflow findings (interval bounds
  exist; the finding layer does not).
- No macro/template expansion modeling — macro bodies are token trees;
  expansions are approximated.
- No runtime evidence — all findings are static; "may" analyses
  over-approximate, "must" analyses under-approximate by design.

## Related documentation

- [`analysis-engines.md`](analysis-engines.md) — engine portfolio and
  orchestration contract
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md) —
  certainty/provenance model
- [`../decisions/diagnostics-model.md`](../decisions/diagnostics-model.md) —
  diagnostics v2 proposal
- [`../decisions/taint-analysis.md`](../decisions/taint-analysis.md),
  [`../decisions/interval-analysis.md`](../decisions/interval-analysis.md),
  [`../decisions/branch-guards.md`](../decisions/branch-guards.md),
  [`../decisions/analysis-orchestration.md`](../decisions/analysis-orchestration.md)
- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md) §2D —
  analysis roadmap
- [`../planning/capability-extensions.md`](../planning/capability-extensions.md) —
  distilled catalog of candidate analytical extensions beyond the roadmap
- [`../audits/2026-12-09-self-analysis-audit.md`](../audits/2026-12-09-self-analysis-audit.md) —
  dogfooding evidence of real findings and false-positive classes

## Evidence basis

Compiled 2026-12-12 from `core/src/dataflow.rs` (`ANALYSES`, fact
payloads), `core/src/fact_store.rs` (`Fact` variants),
`core/src/diagnostics.rs`, `core/src/profiles.rs`,
`core/src/summaries.rs`, the eight `*_CFG_ASSUMPTIONS` provenance
strings, `docs/development/implementation-roadmap.md` §2.2,
`docs/planning/near-term-phase-2.md` §2D, the decision records listed
above, and the 2026-12-09 self-analysis audit.

## Last updated

2026-12-15
