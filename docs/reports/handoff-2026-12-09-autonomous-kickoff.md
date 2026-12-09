# Handoff — Autonomous Kickoff Session (2026-12-09)

## Task Summary

**What was the task?**
Continue the Strata roadmap autonomously per `docs/development/agent-kickoff-prompt.md`: chain Phase 2 items, one feature branch + PR per coherent increment, self-merge after CI, write a handoff when stopping.

**What did you accomplish?**
Four merged PRs this session (all squash-merged; local `main` fast-forwarded each time):

- **PR #182** (`71f566a`) — compile-command variants for `strata entities` C/C++ fact tagging + `CompileEntry::include_directories()` (`-I`/`-isystem`/`-iquote`) in quoted-include resolution. Files: `core/src/build/compile_commands.rs`, `frontends/src/{c,cpp,c_project,cpp_project}.rs`, docs incl. `docs/decisions/compile-command-variants.md`.
- **PR #183** (`f59e989`) — `strata entities` Go/Rust variant tagging: `cli/src/entities.rs` `CFamilyFile` generalized to `VariantFile` (Go/Rust/C/C++); `file_variant()`/`variant_for_range()` per language; `entity_facts` takes `file_variant`; `frontends/src/rust.rs` gained `node_for_range`; new test `entities_command_applies_go_and_rust_variants`.
- **PR #184** (`88cb5ea`) — fact-store lookup columns for remaining fact families: normalized columns + indexes + `FactQuery` filters + `strata facts` CLI flags (5 files, +352/−34).
- **PR #185** (`4496b5b`) — Meson `run_command()`/`generator()` result objects: `MValue::RunCommand{index,check}`/`MValue::Generator(outputs)` bound on assignment; `.returncode()` is `0` under `check: true` (decides `if` arms); `.process()` yields declared `output:` names into `sources:`/`custom_target()` `input:`/`command:` (`MesonTarget` gains `inputs`/`command`); fixed `==`/`!=` folding `Bool(false)` on `Unknown` operands (was wrongly eliminating `if` arms).

**Status:** Complete for this session — stopped after PR #185 with a clean tree; the next roadmap items were scoped but not implemented.

## What You Inspected

- `core/src/build/meson.rs` (~2000 lines) — full eval/exec model; implemented the result-object slice above.
- `core/src/build/cargo.rs` — `DepSource::Registry`, `Dependency` (has `patch: Option<Patch>`, `patch_version_compatible`), `apply_patches` matches `p.registry == "crates-io" && p.name == package`; **no `registry = "..."` dep-key parsing yet** — this is the next Cargo slice.
- `core/src/dataflow.rs` — constant-propagation machinery (`Expr`, `ConstLat`, `Expr::eval`, `constant_propagation`, `ANALYSES`) exists but does **not** fold branches; `FunctionGraph` has `name`/`entry`/`blocks` only — adding a `branches` table means updating ~72 struct literals (mostly tests) — feasible via a brace-matching script, not yet done.
- `frontends/src/rust/cfg.rs` — `rhs_value`/`def_to_expr`/`binary_def_value` already summarize condition expressions to `Expr`; `gen_if`/`gen_while` are the annotation points for branch guards.
- `cli/src/main.rs` — analysis dispatch ~lines 1525–2341; build-model commands (`meson`, `cargo`, ...) ~lines 59–770.
- `docs/development/agent-kickoff-prompt.md`, `docs/development/handoff-template.md`, `docs/project-status.md`, `docs/repository-map.md`, `docs/development/implementation-roadmap.md`.

## What You Changed (this handoff)

- `docs/reports/handoff-2026-12-09-autonomous-kickoff.md` — this file.

## Verification Performed

Per PR, locally and in CI (`build, test, clippy, fmt` — ~45–58s):
`cargo build --workspace --all-targets`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check`. All green on every PR.

## What Remains / Next Candidates (roadmap order)

1. **Roadmap 2.4 Cargo slice (smallest, scoped):** parse `registry = "name"`/`registry = "url"` on dependency specs (string and inline-table forms), record on `Dependency` (new field or extend `DepSource`), and make `apply_patches` only match crates-io patches for deps without an alternate registry. Document that `[patch."url"]` for alternate registries stays unmatched.
2. **Roadmap 2.4 Meson remainder:** `run_command().stdout()/.stderr()` text stays `Unknown` (documented); calls nested inside method receivers (e.g. `x = run_command(...).stdout().strip()`) are still not recorded on the model — top-level `Expr::Call` only.
3. **Roadmap 2.2 branch elimination (large):** add `branches` guard table to `FunctionGraph` (serde-defaulted), annotate Rust `if`/`while` conditions via `rhs_value`→`Expr`, add a `branch-pruning` analysis reusing the const-prop fixpoint, emit facts + `strata dataflow` dispatch. C/C++/Go lowering would follow the same pattern.
4. Other roadmap 2.x items per `docs/development/implementation-roadmap.md` — check `project-status.md` "Last updated" for freshest state.

## Where to Look

- Roadmap: `docs/development/implementation-roadmap.md` (2.2 line ~330s, 2.4 "Remaining deeper semantics" line ~337)
- Status/limitations: `docs/project-status.md` (Meson section ~line 77–81, known-limitations ~line 260)
- Index: `docs/repository-map.md` "Last updated" entries at top of section
- Kickoff rules: `docs/development/agent-kickoff-prompt.md`

## Uncertainty

- Cargo `[patch]` semantics for non-crates-io registries were not fully verified against Cargo docs — treat the slice above as approximation and document it.
- `MValue::Generator` stores only `output:` names; `gen.process()` per-input `@INPUT@` expansion and multi-output-per-input mapping are unmodeled approximations.
