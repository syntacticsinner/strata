# Decision: Dead-Code Entry-Point Model (Capability X2 first slice)

**Status:** Accepted
**Date:** 2026-12-12

## Context and forces

Capability X2 (project-level dead-code/orphan detection) needs a
reachability analysis over the fact store: `symbol` facts enumerate
function entities, `call_edge` facts carry resolved caller→callee
pairs, and `call_candidate` facts carry name-match hints for
unresolved calls. The open question is which entities seed the
reachable set — the "entry-point model" — because a wrong seed set
turns the analysis into noise.

Constraints discovered while surveying the store:

- Call edges are syntax-directed, not type-checked; many callees are
  unresolved (`callee: None`) and surface only as `call_candidate`
  name-match hints (`cli/src/calls.rs`, `attach_unresolved_candidates`).
- Module/file-scope calls are **not** recorded: Python `call_sites`
  covers `function_definition` bodies only, so `if __name__ ==
  "__main__":` blocks and script top level produce no edges; JS
  top-level requires behave similarly.
- `symbol`/`call_edge` facts carry no visibility data — `pub` and
  FFI-export markers remain invisible to a store-only analysis.
  Attributes are now persisted separately as `symbol_attribute`
  facts (2026-12-19 amendment), so `#[test]`/`#[cfg(test)]`/`@Test`
  markers *are* visible.
- Findings must stay honest: this is a candidate generator at
  `Certainty::Likely`, not a gate.

## Decision

`strata dead-code <facts.db> [--store] [--json]` (`cli::deadcode` over
`core::deadcode::dead_functions`) reports function entities with no
resolved call path from any entry point, as `strata-dead-code`
`diagnostic` facts (`AnalysisFinding`/`Warning`, replace-on-rerun —
the `strata oracles` precedent).

**Universe:** every `function:` entity id appearing as a
`symbol` fact (`kind == "function"`) or as a `call_edge` /
`call_candidate` endpoint.

**Graph:** adjacency from `call_edge` (`caller` → resolved `callee`)
*plus* `call_candidate` (`caller` → `candidate`). Candidates are
name-match hints, so reachability is an over-approximation — the
safe direction for a dead-code claim.

**Entry-point roots** (conservative; false "live" beats false "dead"):

1. **`main`** — function entity named `main` with at most one
   container segment (covers file-scope `fn main`/`func main`/C
   `main` and one-level class mains like Java `App.main`).
2. **Test-attributed** — entity whose file path marks tests (a path
   component in `tests`/`test`/`testing`/`__tests__`/`benches`/`bench`,
   or a basename matching `test_*`, `*_test.*`, `*.test.*`, or a
   `test*.py` module) or whose qualified name marks tests (leaf
   `test`/`test_*`/`*_test`/`*_tests`/`Test*`/`*Test`/`*Tests`, or any
   container segment that is a test directory name or `Test*` class),
   *or* whose `symbol_attribute` fact carries a test-marker attribute
   per `semantic_model::is_test_marker_attribute` (`test`/`Test`/
   `bench` leaf names, `cfg(test)` and `cfg(all(..., test, ...))`
   conjuncts — `any`/`not` forms excluded). Added 2026-12-19.
3. Everything reachable from the roots via the graph above.

**Report:** universe members not visited by the BFS become one
`possibly unreachable` diagnostic each, anchored by a `derived_from`
link to the entity's own `symbol` fact (`fact:symbol:{entity_id}`)
when present. Provenance assumptions record the model's blind spots:
unresolved calls, module/file-scope calls, and unrecognized dynamic
entry surfaces (public API consumed externally, FFI/`no_mangle`,
reflection).

## Alternatives considered

- **Zero-indegree reporting ("orphans") instead of reachability:**
  rejected — functions called only by dead code would escape
  detection, which is the main value of the analysis.
- **Visibility/annotation-aware roots (`pub`, `#[no_mangle]`,
  `#[test]`):** partially landed 2026-12-19 — attributes are
  persisted as `symbol_attribute` facts and test markers now root
  reachability (shared with `testimpact` via
  `is_test_marker_attribute`). Visibility (`pub`, `no_mangle`,
  `export`) remains unpersisted and is still rejected for a
  store-only slice until a visibility model lands (capability X19).
- **File-level orphan detection (unimported modules):** deferred —
  module→file resolution is project-layer and per-language; the
  function-level slice ships first.
- **Reusing `concepts`' `entry_point` profile flag:** rejected — it
  is computed at `strata concepts` runtime from source (not stored
  per function except `main`), so a store-only command cannot see it.

## Consequences

- Known false-positive classes, all disclosed in provenance
  assumptions: functions invoked only from module/file scope
  (Python `__main__` blocks, script top level), public library API
  never called internally, FFI/`no_mangle` exports, reflection and
  string-based dispatch the call graph cannot resolve.
- `call_candidate` over-approximation can keep genuinely dead
  same-named functions alive; the bias is deliberate.
- `explain-debt` `derived_from` coverage gains a producer
  (`strata-dead-code`) for the symbol-anchor links.
- Follow-ups: ~~persist visibility on `symbol` facts~~ — landed
  2026-12-19 as `symbol_visibility` facts (`public`/`protected` are
  entry-point roots; see `symbol-visibility.md`); file-level
  orphanage; a `--entry`/`strata.toml` root override once the model
  proves useful on the corpus.
