# Self-Analysis Audit — 2026-12-09

Strata analyzing its own repository: build health, lint/test status, and the tool's own scan/entities/dataflow/calls pipelines run over its own source tree.

## Audit metadata

**Audit title:** Strata self-analysis (dogfooding) audit

**Audit type:** Repository baseline audit (tool-assisted)

**Audit scale:** Repository baseline audit

**Auditor:** Devin

**Date:** 2026-12-09

**Scope:** The full workspace (`core/`, `frontends/`, `cli/`, `tests/`) as both analyzed code and analyzing tool. Included `cargo build`, `cargo clippy --all-targets`, `cargo test`, `strata scan`, `strata entities --db`, `strata dataflow` (unused-variables, unreachable-blocks, dead-stores) over all 60 non-test `.rs` files in `core/src`, `frontends/src`, `cli/src`, and `strata calls` on all three crate roots. Excluded: `strata dataflow`/`calls` on the C/Python/Go/JS/TS/C++ fixture files, `strata concepts`/`search`/`diff` deep dives, and performance benchmarking.

## Context and objectives

**Why this audit?** Verify the repository is healthy (compiles, lints, tests pass) and dogfood Strata's own analysis pipeline on a real Rust codebase to surface both code defects and analyzer limitations.

**What are we trying to learn?**

- Does the workspace build cleanly with no warnings?
- Do all tests pass?
- Does Strata correctly parse and analyze its own source (any parse diagnostics, crashes)?
- Do the data-flow analyses produce real findings or systematic false positives?

**What triggered this audit?** User request to use the project to analyze itself for errors.

## Evidence inspected

**Commands run:**

- `cargo build` — clean, no warnings
- `cargo clippy --all-targets` — clean, zero lints
- `cargo test` — 696 tests, 0 failures (8 suites)
- `strata scan .` — 268 files; 72 Rust, 10 C, 1 C++, plus fixtures
- `strata entities . --db /tmp/strata-self.db` — 96 files, 3,231 symbols, 997 imports, 23,064 call sites; **0 diagnostic facts** (no parse errors anywhere)
- `strata dataflow <file> --analysis {unused-variables,unreachable-blocks,dead-stores}` over all 60 crate `.rs` files — ~200 raw findings, all triaged below
- `strata calls {core,frontends,cli}/src/lib.rs` — **panicked before fix**; after fix: core 880 functions/9,474 call sites (1,202 resolved), frontends 1,035/10,537 (2,745 resolved), cli 91/1,339 (143 resolved)

**Code inspected for triage:**

- `cli/src/concepts.rs:139-180`, `cli/src/entities.rs:122-136`, `frontends/src/js.rs:850-899`, `core/src/plugin.rs:495-536`, `core/src/scan.rs:365-382,695-744`, `core/src/dataflow.rs:430-469` — representative "unused variable"/"dead store" findings; all confirmed false positives (see findings)
- `frontends/src/rust/cfg.rs:1793`, `frontends/src/ts.rs:521`, `core/src/cfgexpr.rs:158`, `core/src/build/cargo.rs:737`, `core/src/config.rs:166`, `frontends/src/python.rs:481` — all "unreachable block" findings; all `loop { ... return }` ancestor-walk shapes, lowering artifacts
- `frontends/src/project.rs:126-209`, `frontends/src/callgraph.rs:185-213,336-358`, `frontends/src/rust.rs:378-406` — root cause of the `strata calls` panic

**Coverage limits:**

- Data-flow analyses were run only on the Rust crates; the C/Python/Go/JS/TS/C++ code in the tree is test fixtures, not production code.
- `strata concepts`, `strata search`, `strata diff`, `strata reach`, and plugin payloads were not exercised in depth.
- Unresolved call edges (~85% of call sites) were not audited for correctness — expected, since cross-crate/stdlib resolution is out of scope for the current call-graph slice.

## Findings

### Finding 1 — `strata calls` panicked on `use super::*` glob imports (RESOLVED)

- **ID:** AUDIT-SELF-001
- **Finding:** `strata calls` (and any `RustProject::call_graph` consumer) panicked with `removal index (is 0) should be < len (is 0)` at `frontends/src/project.rs:175` whenever a module contained `use super::*`, `use crate::*`, or `use self::*`.
- **Affected area:** `frontends/src/project.rs` (`RustProject::resolve_single`), reached via `frontends/src/callgraph.rs` `import_glob`
- **Evidence:** Reproduced on `cli/src/lib.rs` (whose `calls.rs` test module has `use super::*` at line 441). `rust_import` strips the `::*` suffix and stores `module="super"`, `wildcard=true`; `import_glob` then calls `resolve_use(from_file, "super")`, and `resolve_single` removed the `super` segment leaving `segments` empty before `segments.remove(0)`.
- **Impact:** High — crash on idiomatic Rust (`use super::*` in test modules is ubiquitous)
- **Likelihood:** Very high — any crate using glob imports of the parent module crashed
- **Confidence:** High — reproduced, root-caused, fixed, regression-tested
- **Type:** Observed defect
- **Recommended action:** Done — `resolve_single` now returns a `Resolution` to the base module when the path is a bare `crate`/`self`/`super` prefix; regression test `project::tests::resolves_bare_module_prefixes` added. All three crate roots now produce call graphs.
- **Status:** Resolved (fixed in #187)

### Finding 2 — Closure captures are invisible to Rust data-flow analyses

- **ID:** AUDIT-SELF-002
- **Finding:** Variables used only inside closures are reported as `unused-variables` and `dead-stores`. This was the dominant false-positive class: `repo_root`/`dir`/`compile_defines`/`specifier`/`stdout`/`tx`/`stderr`/`stderr_tx`/`repo`/`gen`/`graphs`/`symbols`/`facts` findings all traced to `move ||`/`|x| ...` captures the CFG lowering does not connect to outer defs.
- **Affected area:** `frontends/src/rust/cfg.rs` (and likely all six CFG lowerings — the same pattern appears in JS/TS/Python/Go/C findings)
- **Evidence:** Verified `cli/src/concepts.rs:157-160` (`repo_root` captured by `rel_of` closure), `cli/src/entities.rs:122-136` (`compile_defines` captured by `extra_variant`), `frontends/src/js.rs:859-868` (`specifier` captured by `push`), `core/src/plugin.rs:504-517` (`stdout`/`tx`/`stderr`/`stderr_tx` moved into `thread::spawn`)
- **Impact:** Medium — analyses are noisy on closure-heavy Rust; real unused variables are hard to spot
- **Likelihood:** Certain — closures are pervasive
- **Confidence:** High — every sampled finding confirmed as capture-related
- **Type:** Observed gap (analyzer limitation, not a code defect)
- **Recommended action:** Record closure-capture uses in the CFG lowering (treat captured outer defs as used at closure creation, or thread closure bodies into the parent's use set). Done — all six CFG lowerings now emit free variables of nested function-likes as capture uses of the enclosing function: Rust (`closure_capture_uses`, pre-existing), Python (`lambda_capture_uses`/`def_capture_uses`), JS/TS (nested function/arrow lowering), Go (`func_literal_capture_uses`, pre-existing), C/C++ (GNU nested `function_definition`s via `nested_def_capture_uses`; C++ local-class methods cannot capture so emission is C-gated). Go was verified already covered.
- **Status:** Resolved

### Finding 3 — Import bindings reported as unused/dead

- **ID:** AUDIT-SELF-003
- **Finding:** `use` imports are recorded as defs but their uses (paths like `Hash::new`, trait-method calls like `.read_to_end()` via `Read`/`PermissionsExt`, type positions like `SerializeMap`) are not recorded as uses, so imports flag as unused-variables/dead-stores.
- **Affected area:** Rust CFG lowering use-recording (`frontends/src/rust/cfg.rs`)
- **Evidence:** `unused 'Hash'/'Hasher'` (`cli/src/calls.rs:169`), `'Fact'` (`calls.rs:344`), `'SerializeMap'` (`core/src/build/package_json.rs:166`), `'PermissionsExt'` (`core/src/plugin.rs:654,876`, `core/src/build/cmake.rs:1312`), `'Read'` (`core/src/scan.rs:264`), `'GitignoreBuilder'` (`core/src/scan.rs:637,711`), `'SemVer'`, `'BinOp'/'Expr'/'UnOp'`, `'SK'`, `'V'`
- **Impact:** Medium — same noise problem as Finding 2; also means "unused import" detection (a likely future analysis) would be unreliable
- **Likelihood:** Certain
- **Confidence:** High — pattern consistent across all sampled cases
- **Type:** Observed gap
- **Recommended action:** Record path-head and trait-import uses in the lowering; track as prerequisite for any future unused-import analysis. Done — path heads (`a` in `a::b`) count as uses; type positions now count (`let`/param/closure-param ascriptions, nested item signatures, type arguments); and `recv.m()`/`Path::m()` calls plus `ident.ident(` shapes inside macro token trees record uses for matching well-known trait names via the documented `TRAIT_ITEMS` heuristic table (over-approximates: inherent methods and colliding unused imports are masked; renamed/glob imports unmatched). Verified: `unused-variables` on `cli/src/calls.rs`, `core/src/plugin.rs`, `core/src/scan.rs` now reports 0 findings (previously `Hash`/`Hasher`/`PermissionsExt`/`Read`/`SerializeMap`).
- **Status:** Resolved

### Finding 4 — Pattern bindings, `_`-prefixed names, and `self` not exempted

- **ID:** AUDIT-SELF-004
- **Finding:** Match/`if let` pattern bindings named `None`/`Some` are treated as variable defs and flagged unused; `_`-prefixed bindings (`_dir`, `_text`, `_output`, `_input_file`, `_comments`) and `self` receivers are flagged despite being idiomatically intentional.
- **Affected area:** `unused-variables`/`dead-stores` analyses in `core/src/dataflow.rs` + CFG lowerings
- **Evidence:** Dozens of `unused 'None'` findings (e.g. `cli/src/entities.rs:247-261`, `core/src/build/meson.rs`); `unused 'self'` across serde `Visitor` impls in `core/src/build/package_json.rs`; `unused '_dir'` across `frontends/src/*_project.rs` test helpers
- **Impact:** Low-Medium — pure noise; `_`/`self` exemption is trivial, `None`-pattern defs are a lowering bug
- **Likelihood:** Certain
- **Confidence:** High
- **Type:** Observed gap
- **Recommended action:** Done — `unused_variables`/`dead_stores` now skip `_`/`_name`/`self` bindings, and Rust pattern lowering treats uppercase-starting pattern identifiers as enum-variant/constant patterns rather than bindings (`None`/`Some`/unit variants no longer produce defs).
- **Status:** Resolved

### Finding 5 — `unreachable-blocks` false positives on `loop` constructs

- **ID:** AUDIT-SELF-005
- **Finding:** All 9 unreachable-block findings are phantom join blocks after `loop { ... return ... }` ancestor-walk patterns; no real unreachable code exists.
- **Affected area:** CFG lowerings for Rust/Python/TS plus `core` parsers (`cfgexpr.rs`, `package_json.rs`, `meson.rs`, `cargo.rs`, `config.rs`)
- **Evidence:** `simple_pattern_name` (`frontends/src/rust/cfg.rs:1793`), `attribute_root` (`frontends/src/python.rs:481`), `unwrap_ts_expr` (`frontends/src/ts.rs:521`), `parse_string` (`core/src/cfgexpr.rs:158`), `workspace_manifest_path` (`core/src/build/cargo.rs:737`), `discover_with_global` (`core/src/config.rs:166`), `gen_if`/`parse_args`/`resolve_subst` — all `loop` + `match`/`return` shapes
- **Impact:** Low — the analysis currently has no true positives on this codebase; erodes trust
- **Likelihood:** Certain on loop-heavy code
- **Confidence:** Medium-High — consistent shape across all findings; not exhaustively proven for every block
- **Type:** Observed gap
- **Recommended action:** Done — `unreachable_blocks` now reports only non-empty unreachable blocks, suppressing the phantom empty join blocks emitted after diverging `loop` bodies while preserving reports for blocks that contain real statements.
- **Status:** Resolved

### Finding 6 — Positive: clean baseline

- **ID:** AUDIT-SELF-006
- **Finding:** `cargo build`, `cargo clippy --all-targets`, and `cargo test` (696 tests) are all clean; `strata entities` produced zero parse diagnostics across 96 files; all three crate-root call graphs now build successfully.
- **Affected area:** Workspace-wide
- **Evidence:** Command output summarized above
- **Type:** Positive observation
- **Status:** N/A

## Summary

**Overall assessment:** The codebase is healthy — zero compiler warnings, zero clippy lints, all tests pass, and Strata parses its own source with no diagnostics. Self-analysis found **one real bug** (the `use super::*` call-graph panic, now fixed with a regression test) and confirmed that the data-flow analyses were too noisy on idiomatic Rust to surface real defects without triage. The noise-reduction passes are now in place: intentional `_`/`self` names, Rust variant/constant patterns, and empty structural unreachable blocks no longer produce findings, and Rust closure/async captures and path-head uses are recorded; trait-method/type-position import uses and the non-Rust closure lowerings remain.

**Key themes:**

- Dogfooding works: running the tool on itself found a crash that unit tests missed (no fixture exercised `use super::*` glob imports through `call_graph`).
- The Rust CFG lowering records defs more faithfully than uses — uses inside closures, path heads, trait methods, and pattern positions are under-recorded.

**Positive observations:**

- Clean build/lint/test baseline; zero parse diagnostics on self-scan.
- The panic fix also improves `use super::*` glob resolution semantics (parent-module functions now import correctly).

**Areas of concern:**

- Data-flow finding noise (Findings 2–5) will mask real bugs until use-recording gaps are addressed.
- Call-graph resolution rate is ~10–26% of call sites; expected for the current slice but worth tracking as frontends deepen.

## Recommendations

**Immediate actions (high priority):**

- [x] Fix `resolve_single` empty-segments panic + add regression test (done; merged in #187)

**Short-term actions (medium priority):**

- [ ] Extend closure-capture use recording to the Python/Go/C/JS/TS CFG lowerings (Finding 2; Rust done)
- [ ] Record trait-method and type-position import uses (Finding 3; Rust path heads done)
- [x] Exempt `_`-prefixed names, `self`, and variant patterns; suppress empty structural unreachable blocks (Findings 4–5)
- [x] Add `use super::*` call-graph coverage via `callgraph::tests::resolves_super_glob_imports` (temp crate; avoids perturbing the pinned vertical-slice fixture)

**Long-term actions (low priority):**

- [ ] Re-run this self-analysis after use-recording fixes; expect unused-variables/dead-stores counts to drop sharply
- [ ] Consider a `strata audit`/`strata doctor` style command that runs the standard self-check pipeline

**Process improvements:**

- [ ] Record analyzer false-positive classes in `docs/risks-and-unknowns.md` or frontend docs so future audits don't re-triage them

## Follow-up

**Who is responsible for follow-up?** Next agent/session — findings tracked in [`findings-index.md`](findings-index.md)

**When should this audit be repeated?** After the use-recording fixes land, or at the next milestone audit

**How will findings be tracked?** [`findings-index.md`](findings-index.md) — AUDIT-SELF-001 through AUDIT-SELF-006

## Related documentation

- [`audit-template.md`](audit-template.md) — template used
- [`finding-format.md`](finding-format.md) — finding format
- [`findings-index.md`](findings-index.md) — findings index
- [`../project-status.md`](../project-status.md) — current implementation state

## Last updated

2026-12-10
