# Handoff — 2026-12-10: AUDIT-SELF-002/003 closure + taint call-context

## Task Summary

**What was the task?**
Autonomous session per `docs/development/agent-kickoff-prompt.md`: land outstanding
PRs, then work through the 2026-12-09 self-analysis audit findings and continue
into the next roadmap items.

**What did you accomplish?**

- Merged PR #208 (`ci(release): automate releases with release-plz`) — it had
  3 unpushed commits and a conflict with `main`; pushed, CI green, merged.
- Merged PR #198 (`feat: interprocedural parameter/return constant summaries
  (2D/D4)`) — resolved a heavy merge conflict against `main` (union of
  `branches`/`params`/`qualifier` fields across all six `cfg.rs` frontends plus
  a `taint_def_sources` self-referential `x = x` fix in `core/src/dataflow.rs`),
  pushed merge commit `4f37ef5`, CI green, merged as `92896df`.
- **AUDIT-SELF-002 (resolved, PR #214):** closure/deferred-graph capture uses
  for the remaining CFG lowerings — Python (`lambda_capture_uses`/
  `def_capture_uses`), JS/TS (nested function/arrow), C/C++ (GNU nested
  `function_definition`, C-gated via `nested_captures`; `gen_seq` needed an
  explicit `function_definition` passthrough since it isn't in
  `is_statement_kind`). Go and Rust were already covered.
- **AUDIT-SELF-003 (resolved, PR #214):** Rust import-use recording —
  type-position uses (`let`/param/closure-param ascriptions, nested item
  signatures via `gen_item`, type arguments) and a documented `TRAIT_ITEMS`
  heuristic table mapping common std/extension trait names to method/assoc-fn
  names for `recv.m()`/`Path::m()` calls, including `ident.ident(` shapes
  inside macro token trees (`push_trait_uses_in_token_tree`). Self-analysis
  `unused-variables` now reports 0 findings on `cli/src/calls.rs`,
  `core/src/plugin.rs`, `core/src/scan.rs`.
- **Taint call-context (PR #215):** `TaintedUse.call_context` records callees
  of calls whose args/receiver read the used variable — first slice of
  call-use recording (2D/D6 item 3). Rust `expr_summary` unwraps `&`/`&mut`
  so `exec(&cmd)` attributes `cmd`→`exec`. Persisted additively on
  `tainted_use` facts; text output prints it.

**Status:** Complete for the batches above; roadmap work continues.

### What You Inspected

- `frontends/src/{rust,python,js,ts,c,cpp,go}/cfg.rs` — CFG lowerings
- `core/src/dataflow.rs` — analyses incl. `taint_analysis`, `CallRecord`,
  `TaintedUse`
- `core/src/fact_store.rs` — `Fact::TaintedUse` serialization/parsing
- `docs/audits/2026-12-09-self-analysis-audit.md`, `findings-index.md`
- `docs/planning/near-term-phase-2.md`, `docs/architecture/payload-catalog.md`
- `docs/decisions/taint-analysis.md`

### What Remains / Where to Look

- **`CallRecord` population for non-Rust frontends** — only
  `frontends/src/rust/cfg.rs` emits `Statement.calls` today, so
  `call_context` (and interprocedural summaries, `strata summaries`) are
  Rust-only. Next increment investigated but not started: Python
  (`frontends/src/python/cfg.rs`) — it already has `rhs_value`/`def_to_expr`
  helpers mirroring Rust's; needs a `pending_calls` field on `CfgBuilder`,
  `collect_calls`/`call_record` for tree-sitter-python `call` nodes
  (`function` field; `attribute` callees → `method=true`, receiver = `object`
  child), `uses_of` changed `&self`→`&mut self`, and `emit()` draining
  `pending_calls` into `stmt.calls` (careful: `uses_of` is called in ~90
  places incl. non-emitting contexts like guards/capture analysis — dangling
  pending calls would mis-attribute; Rust's `emit` wrapper at ~line 493 is
  the model to mirror). Then Go, JS/TS (`js::cfg` shared), C/C++.
- **Planning docs are stale in places:** `near-term-phase-2.md` "Missing"
  lists predate F4/F5/F6/F7, E1, G1/G2 implementations — verified implemented:
  concept relations (`RelationKind`/`apply_relations`), `confirm`/`overrides`,
  `strata.toml` concept paths, file-defined concepts in `diff`, migration
  registry (`MIGRATIONS`/`PRAGMA user_version`), payload catalog doc,
  `strata corpus run`, `--json` on nearly all commands. Genuinely open:
  E5 graph projections, E6 artifact-store generalization, G2 `schema`
  markers on CLI `--json` outputs (documented as unversioned in
  `docs/architecture/payload-catalog.md`), G4 trust levels beyond
  trusted-local, D6 items 4–6 (null/optional reasoning, resource/effect
  summaries, bounded symbolic execution), 2H corpus baseline runs (need
  network checkouts of pinned repos in `corpus/manifest.toml`).
- **project-status.md item 8 is stale** — says "no concept relationships,
  human confirmation" but F4/F5 are implemented; worth a docs pass.
- Five dependabot branches on origin (rusqlite, toml, tree-sitter,
  tree-sitter-python, actions/checkout) remain unaddressed.

### Verification Performed

- `cargo build --workspace --all-targets`, `cargo test --workspace`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — all green before each PR.
- Self-analysis probes: `strata dataflow --analysis unused-variables` and
  `--analysis taint-analysis` on synthetic + repo files.

### Uncertainty

- The `TRAIT_ITEMS` heuristic is deliberately over-approximate (documented in
  `CFG_ASSUMPTIONS`); renamed/glob trait imports and non-table traits remain
  unmatched — acceptable per audit recommendation but worth revisiting if
  unused-import analysis becomes a real feature.
- `call_context` matches by variable name within a statement; a variable
  read both as a call arg and elsewhere in the same statement gets the
  context on all its uses in that statement (documented approximation).
