# Handoff — 2026-12-11 (strata-result/1 envelope + C++ CFG gap closures + DOC audit remediation)

## Task Summary

**What was the task?**
Autonomous multi-task session per `docs/development/agent-kickoff-prompt.md`:
continue Phase 2 roadmap work in coherent PR-sized batches.

**What did you accomplish?**
Three merged PRs plus one docs PR:

- PR #218 (`73852de`) — `strata-result/1` structured result envelope
  (`core::result`: `ResultEnvelope`/`SnapshotInfo`/`ResultStatus`/
  `PageInfo`) wrapping every `--json` command payload across
  `cli/src/main.rs` + `cli/src/summaries.rs` (~20 commands); advertised
  in `plugin::SUPPORTED_PAYLOADS`; decision
  `structured-query-results.md` marked Accepted; roadmap 2G/G1 first
  slice done.
- PR #219 (`629b1af`) — C++ try/catch exception edges + if-init
  conditions in the shared `c::cfg` builder.
- PR #220 (`581b8a6`) — C++ lambdas lower to `<lambda@LINE:COL>`
  graphs; closes the last documented C++ CFG subset gap.
- Docs PR (this branch) — DOC-001–DOC-006 audit findings resolved;
  session handoff written.

**Status:**
- [x] Complete

## What Was Inspected

**Files examined:**
- `frontends/src/c/cfg.rs` — shared C/C++ CFG builder (~3000 lines):
  `CfgBuilder`, `gen_seq`/`gen_node`/`gen_cond`/`gen_value`,
  `param_defs`, `nested_def_capture_uses`, collect_* traversals
- `frontends/src/cpp/cfg.rs` — `CPP_CFG_ASSUMPTIONS`,
  `graphs_with_variant_fn` graph walk
- `frontends/src/js/cfg.rs`, `frontends/src/python/cfg.rs` — nested
  function-like/lambda graph conventions (`<lambda@LINE:COL>`,
  `fn_capture_uses`)
- tree-sitter-cpp `node-types.json` — `condition_clause`
  (`initializer`/`value` fields), `try_statement` (`body` +
  `catch_clause` children), `catch_clause` (`parameters`/`body`),
  `lambda_expression` (`captures`/`declarator`/`body` fields),
  `lambda_capture_initializer` (`left`/`right` fields)
- `docs/audits/findings-index.md`, `docs/reports/README.md`,
  `docs/development/handoff-template.md`

## What Changed

**Files created:**
- `docs/reports/handoff-2026-12-11-strata-result-cpp-cfg-docs.md` — this file

**Files modified (docs PR):**
- `docs/audits/findings-index.md` — DOC-001–006 → Resolved; stats
  corrected (Open 0, In progress 2, Resolved 12, N/A 3); evidence
  basis updated (non-Rust closure lowerings now recorded)
- `docs/glossary.md`, `docs/planning/research-backlog.md`,
  `docs/decisions/README.md`, `docs/development/testing.md` —
  "Last updated" dates refreshed to last-content-modified dates
- `docs/repository-map.md` — changelog entry for the C++ CFG work

## Key Implementation Notes (for future CFG work)

- **Try/catch model:** catch entries + join block are allocated BEFORE
  lowering the try body so the body's block range is contiguous;
  exception edges are added from the entry block (straight-line bodies
  create no blocks of their own) plus every block created during body
  lowering. Nested try/catch bodies fall inside the outer region and
  correctly get outer catch edges.
- **Condition declarations** (`if (T x = e)`): the initializer lives on
  the `declaration` node's own `value` field — there is NO
  `init_declarator` wrapper (verified via `to_sexp()`). Handled by
  `gen_condition_declaration`, which lowers the value before binding.
- **Lambda capture uses:** `lambda_capture_uses` builds the lambda
  graph and takes `reaching_definitions` entries with empty `reaching`
  (same rule as `nested_def_capture_uses`), plus capture-specifier
  reads via `capture_spec_uses` (`[x]`/`[&y]` names and
  `[z = init]` right-hand sides are enclosing uses; init-capture
  `left` names bind inside the lambda graph like parameters).
- **Lambda graphs:** `cpp::cfg::graphs_with_variant_fn` matches both
  `function_definition` and `lambda_expression`; nested lambdas get
  their own graphs recursively.

## What Remains

**Unfinished work:**
- [ ] `strata-error/1` structured errors — decision spec exists
  (`{schema, code, message, context}` + exit-code classes) but ~95
  `eprintln!("error…")`/`ExitCode::FAILURE` sites in `cli/src/main.rs`
  need per-site `code` assignment; needs a dedicated batch
- [ ] `--format json|text` alias (deprecate `--json`)
- [ ] Cursor pagination, snapshot revision/config fingerprint,
  per-command payload normalization (2G/G1 remainder)
- [ ] `strata-facts/1`/`strata-diagnostics/1`/`strata-build-model/1`
  payload schemas (2G/G2; `strata-facts/1` already advertised for the
  export format)
- [ ] Plugin-fact provenance write path (contract defined, no producer)
- [ ] Rust `?` CFG edges — verify current state; `try_operator`
  handling may already exist (`docs/decisions/rust-try-cfg-edges.md`)
- [ ] Larger roadmap items: 2.1 type information, 2.3 storage,
  2.5 plugin sandboxing/protocol v2, 2.7 semantic fabric, 2H corpus
  pilot runs

**Known issues:**
- Lambda parameter default arguments (`[](int x = f())`) unmodeled —
  consistent with regular C++ function params
- Uncaught `throw` kills the path (propagation to caller unmodeled) —
  documented in `CPP_CFG_ASSUMPTIONS`
- Exception edges are block-granularity over-approximation (any
  statement may throw, catch types unmatched) — same style as Python

## Where to Look

- `frontends/src/c/cfg.rs` — `gen_try`, `gen_catch`,
  `gen_init_statement`, `gen_condition_declaration`,
  `build_lambda_graph`, `lambda_capture_uses`, `capture_spec_uses`
- `frontends/src/cpp/cfg.rs` — `CPP_CFG_ASSUMPTIONS`, graph walk
- `core/src/result.rs` — envelope types
- `cli/src/main.rs` — `print_model_json` + envelope call sites
- `docs/decisions/structured-query-results.md` — deferred items list
- `docs/audits/findings-index.md` — only F1/F3 remain In progress

## Verification Performed

- `cargo build --workspace --all-targets` — clean
- `cargo test --workspace` — 385 core + 352 frontends + others, all pass
- `cargo clippy --workspace --all-targets -- -D warnings` — clean
- `cargo fmt --all -- --check` — clean
- CI green on PRs #219, #220 before squash-merge

## Uncertainty

- `strata dataflow` on real-world C++ with heavy lambda/try usage not
  smoke-tested beyond unit fixtures — corpus pilot (2H) would exercise it
- Whether `strata-error/1` should emit on stderr vs stdout when `--json`
  is passed is undecided in the decision record (spec shows the object
  shape only)
