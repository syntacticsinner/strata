# Handoff: Phase 2 — Available Expressions, Plugin Runtime + Command Schemas, Meson Build Model

**Date:** 2026-12-08
**Session:** Autonomous multi-task session per [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md)

## Task Summary

**What was the task?**
Pick and complete multiple larger Phase 2 roadmap items autonomously, one PR per coherent boundary.

**What did you accomplish?**
Four slices, all merged to `main`:

1. **Expression-level available-expressions analysis (roadmap 2.2)** — PR [#108](https://github.com/syntacticsinner/strata/pull/108), merged `1c1f466`. New eighth data-flow engine `available_expressions` in `core::dataflow`: a forward must-analysis over the compound `Expr` trees recorded in `Definition.value`, reporting per-block entry/exit expression sets plus `ExprRecompute` records (common-subexpression candidates). `Expr`/`UnOp`/`BinOp` gained `PartialOrd`/`Ord`/`Hash` + `Display`; new `Fact::AvailableExpressions` fact type; `strata dataflow --analysis available-expressions` works on all five frontends (Rust/Python/Go/C/JS CFGs). Caveat: expression availability covers definition RHS only — condition and call-argument expressions are not recorded as `Expr` uses (documented in `analysis-engines.md`).
2. **Plugin runtime slice (roadmap 2.5)** — PR [#109](https://github.com/syntacticsinner/strata/pull/109), merged `34711f7`. `core::plugin`: `plugin.toml` manifest discovery, protocol-v1 JSON-over-stdio request/response, `run_plugin` host (cwd = plugin dir, capability enforcement, timeout kill, bounded stdout/stderr), `strata plugin list`/`plugin run`, example Python plugin `plugins/echo/`. Decision record: [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md).
3. **Meson.build parser (roadmap 2.4)** — PR [#110](https://github.com/syntacticsinner/strata/pull/110), merged `bcb3057`. `core::meson` (~1600 lines): tokenizer + recursive-descent parser for a documented `meson.build` subset — `project()` metadata, build targets (`executable`/`library`/`shared_library`/`static_library`/`both_libraries`/`jar`, including the `target = fn(...)` assignment idiom), `custom_target()`/`configure_file()` outputs, `dependency()`/`subdir()` refs (parent-scope variables, once-per-file canonical-path cycle guard), `meson_options.txt` `option()` declarations resolved via `get_option()`. `if`/`foreach` blocks are transparent over-approximation; unmodeled expressions evaluate to `MValue::Unknown`. `strata meson <meson.build>` gated on `build-model` engine. Fixture `tests/fixtures/meson-sample/`.
4. **Plugin command-level schemas (roadmap 2.5 follow-on)** — PR [#111](https://github.com/syntacticsinner/strata/pull/111), merged `94fffbf`. `plugin.toml` `[commands.<name>]` tables (`CommandSpec`/`JsonSchema`/`JsonType`): `description` + `input`/`output` schemas in a JSON-Schema subset (`type`/`required`/`properties`/`items`/`enum`). Host validates request input before spawn and response output before returning; spec names must be ⊆ `capabilities`. `strata plugin list` prints specs; `plugins/echo` declares schemas.

**Status:** Complete.

## What You Inspected

- `docs/development/agent-kickoff-prompt.md`, `docs/development/implementation-roadmap.md` (2.2/2.4/2.5), `docs/architecture/analysis-engines.md`, `docs/architecture/representations.md`
- `core/src/dataflow.rs`, `core/src/fact_store.rs`, `core/src/plugin.rs`, `cli/src/main.rs` (dispatch/gating patterns), `tests/fixtures/{cmake,cargo}-sample/` (fixture conventions)
- `docs/decisions/plugin-runtime.md` (schema ownership left to commands — guided slice 4)

## What You Changed

- Created: `core/src/meson.rs`, `core/src/plugin.rs`, `plugins/echo/{plugin.toml,echo.py}`, `tests/fixtures/meson-sample/`, this report
- Modified: `core/src/dataflow.rs` (available-expressions engine, `Expr` derives/`Display`), `core/src/fact_store.rs` (`Fact::AvailableExpressions`), `core/src/lib.rs`, `cli/src/main.rs` (`--analysis` flag, `plugin`/`meson` subcommands), `cli/tests/integration.rs`, docs (project-status, repository-map, implementation-roadmap, analysis-engines, representations, plugin-runtime decision)

## What Remains

- **Roadmap 2.2:** interprocedural analysis; expression uses in conditions/call args still unrecorded.
- **Roadmap 2.4:** Meson `if`/`foreach` condition/loop evaluation, `run_command()`/generator objects, `meson.options` (new-style) files; CMake generator expressions/`CACHE` semantics; Cargo alternate registries/profile application.
- **Roadmap 2.5:** command payloads carrying serialized strata entities (e.g. `facts`/`classify` — semantic model types are not `Serialize` yet), stronger sandboxing (v1 = process isolation + timeout for trusted plugins, not a security boundary), persistent/streaming protocol (v2).
- **Known issue fixed during session:** plugin tests shared pid-based temp dirs → per-test unique tags; Meson assignment-RHS calls (`lib = static_library(...)`) initially skipped → `Stmt::Assign` now dispatches call side effects.

## Where to Look

- Start: `docs/project-status.md`, `docs/development/implementation-roadmap.md` §2.2/2.4/2.5
- Code: `core/src/{dataflow,plugin,meson}.rs`, `cli/src/main.rs` (`meson`, `plugin`, `dataflow` dispatch)
- Decisions: `docs/decisions/plugin-runtime.md`

## Verification Performed

```bash
cargo build --workspace --all-targets
cargo test --workspace        # all suites pass (meson: 10 tests, plugin: 12 tests)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
./target/debug/strata meson /tmp/meson-demo/meson.build   # smoke test
./target/debug/strata plugin list plugins                # shows command specs
./target/debug/strata plugin run plugins/echo ping --input ping.json
```

CI (`build, test, clippy, fmt`) passed on all four PRs before squash-merge.

## Uncertainty

- Meson parser covers a documented subset only — real-world `meson.build` files using unmodeled constructs degrade to `MValue::Unknown`/skipped statements rather than errors; coverage against a large corpus (e.g. systemd, GLib) is untested.
- Plugin schema subset intentionally excludes JSON-Schema composition (`$ref`, `anyOf`, `pattern`, etc.).

## Commits

```
1c1f466 - feat(dataflow): add available-expressions analysis (#108)
34711f7 - feat(plugin): add out-of-process plugin runtime (protocol v1) (#109)
bcb3057 - feat(build): add Meson.build parser and strata meson command (#110)
94fffbf - feat(plugin): add per-command input/output schemas to plugin.toml (#111)
```

**Branch:** `main` (all work merged; feature branches deleted)
