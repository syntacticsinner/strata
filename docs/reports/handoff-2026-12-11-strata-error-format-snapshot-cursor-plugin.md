# Handoff — 2026-12-11 (strata-error/1 + --format + snapshot identity + cursor pagination + plugin-fact provenance)

## Task Summary

**What was the task?**
Autonomous multi-task session per `docs/development/agent-kickoff-prompt.md`:
continue Phase 2 roadmap work in coherent PR-sized batches, taking on
larger tasks.

**What did you accomplish?**
Five merged PRs completing nearly all of roadmap 2G (structured CLI
results) plus the plugin-fact provenance write path:

- PR #223 (`ef87264`) — `strata-error/1` structured errors:
  `core::error::ErrorEnvelope`/`ErrorClass` (kebab-case classes
  usage/not-found/analysis-failed/internal) emitted on **stderr** for
  every `--json` command failure via `cli_error` in `cli/src/lib.rs`;
  ~96 failure sites converted to stable snake-case codes
  (`not_found`/`usage`/`parse_failed`/`analysis_failed`/`store_error`/
  `io_error`/`serialization_failed`/`internal_error`).
- PR #224 (`8a411fe`) — `--format json|text` alias: `normalize_format_args`
  in `cli/src/main.rs` rewrites `--format json`/`--format=json` → `--json`
  and drops `text` spellings before dispatch; `--json` retained.
- PR #225 (`8c58d6f`) — snapshot identity: `core::vcs::head_revision`
  reads `.git` metadata directly (loose refs, `packed-refs`,
  `commondir` worktrees, detached HEAD; no subprocess) →
  `snapshot.revision` (12-char, omitted outside worktrees);
  `SnapshotInfo::for_path_with_config` attaches hex
  `ProjectConfig::fingerprint` → `snapshot.config_fingerprint` on
  config-discovered `--json` arms.
- PR #226 (`73f69ea`) — keyset cursor pagination for `strata facts`:
  `FactQuery::after_id` + `FactStore::query_page` (shared `exported_sql`
  builder now SELECTs row `id`) emit last-row-id `page.cursor` on full
  `--limit` pages; `--cursor <id>` flag; `cursor` echoed in request params.
- PR #227 (`3e3ebda`) — plugin-fact provenance write path:
  `strata plugin run --db <facts.db>` stores `strata-facts/1` output via
  `cli::facts::import_plugin_facts`, retagging per
  `plugin-payload-catalog.md` §3 (producer `plugin:<name>`, manifest
  `producer_version`, `source_kind: plugin`, certainty reset to
  `possible`, `trust:<level>` assumption). Non-array output rejected.

**Status:**
- [x] Complete

## What Was Inspected

- `cli/src/main.rs` (~5000 lines): all `--json` command arms, arg-parsing
  loops (`for arg in args.by_ref()` vs `while let Some(arg) = args.next()`),
  ~96 `eprintln!("error ...")` failure sites
- `core/src/result.rs` — `ResultEnvelope`/`SnapshotInfo`/`PageInfo`
- `core/src/fact_store.rs` — `FactQuery`, `query_exported`, `export_facts`,
  `import_facts`, migration registry
- `core/src/plugin.rs` — `PluginTrust`/`PluginContext`/`SUPPORTED_PAYLOADS`/
  protocol-v1 request/response
- `core/src/config.rs` — `ProjectConfig::fingerprint` (FNV-1a u64, pre-existing)
- `docs/decisions/structured-query-results.md`,
  `docs/decisions/plugin-payload-catalog.md`,
  `docs/planning/near-term-phase-2.md` (2G acceptance criteria)

## Key Implementation Notes (for the next agent)

- `cli_error(json, code, class, message)` lives in `cli/src/lib.rs` (the
  lib crate — `main.rs` is a thin shell over `strata_cli` modules; a fn
  defined in `main.rs` is NOT visible to `cli/src/*.rs` modules).
  Text mode prints the message verbatim (messages already carry the
  `error` wording); JSON mode emits the envelope on stderr.
- `cli_error` returns `ExitCode`; ~31 call sites are tail expressions
  (no `return`/semicolon) — clippy `needless_return` drove that shape.
- `normalize_format_args` runs once in `main()` before dispatch, so ALL
  `--json` commands accept `--format` for free. Invalid/missing values
  pass through to `usage()`. `--format` as a *value* is not supported.
- `SnapshotInfo::for_path` now does a `.git` walk per call — cheap
  (few file reads) but note it runs even for `facts.db`-scoped commands.
- `exported_sql` SELECTs `id` as column 13 always; `ExportedFact` mapping
  ignores it. `query_page` cursor rule: `Some(last_id)` iff
  `returned == limit && returned > 0`.
- `plugin run --db` requires output to be a JSON *array* of
  export-format fact rows; the plugin response `output` field is the
  array itself (protocol envelope is stripped by `run_plugin`).
- Plugin trust string for the `trust:<level>` assumption comes from
  `serde_json::to_value(manifest.trust)` (kebab-case).

## What Remains

2G is now down to ONE deferred item:

- **Per-command payload normalization** inside `strata-result/1`
  `results` — deliberately deferred "once consumers exist" per the
  decision; do not implement speculatively.
- Cursor pagination beyond `strata facts`: `search` orders by FTS rank
  (not keyset-stable), `reach`/`callers`/`callees` have no limit/cursor
  yet — small follow-ups if wanted.

Other roadmap items untouched this session (all large):
- 2.1 type information, 2.3 finer invalidation, 2.7 semantic fabric
- 2H corpus pilot runs (needs real corpus + baselines)
- `strata analyze` umbrella command (G5) — pass metadata (D1) exists in
  `core::passes`, but the command arms' orchestration lives inline in
  `cli/src/main.rs`; a real implementation means extracting per-command
  pipelines into `cli/src/*.rs` lib functions first
- Audit findings F1 (variant derivation for remaining producers/build
  config) and F3 (capability facts) — In progress, research-flavored
- Plugin sandboxing/protocol v2 (blocked on WASM spike, M7)
- `strata-diagnostics/1`/`strata-build-model/1` payload schemas —
  defined only as Proposed decisions (`diagnostics-model.md`,
  `canonical-build-model.md`); canonical `BuildProject` not implemented

## Where to Look

- `core/src/error.rs`, `core/src/result.rs`, `core/src/vcs.rs`,
  `core/src/fact_store.rs` (`FactQuery::after_id`, `query_page`,
  `exported_sql`)
- `cli/src/lib.rs` (`cli_error`), `cli/src/main.rs`
  (`normalize_format_args`, `main()` arg setup, `plugin run --db` arm),
  `cli/src/facts.rs` (`import_plugin_facts`)
- `docs/decisions/structured-query-results.md` — all status/evidence
  sections now reflect implemented state
- `docs/repository-map.md` changelog — per-PR entries for all five

## Uncertainty

- `strata-error/1` `class`/`exit code` mapping: all failures still exit
  1 (`ExitCode::FAILURE`); the class field carries the taxonomy. If a
  consumer needs distinct exit codes (e.g. 2 for usage), that is a
  deliberate follow-up, not yet decided.
- `--format` preprocessing is global: `--format json` on a non-`--json`
  command (`export`, `plugin run`) becomes a stray `--json` arg →
  `usage()`; `--format text` is silently dropped everywhere. Acceptable
  but worth knowing.
- `snapshot.revision` resolves the *enclosing* worktree HEAD even for
  `facts.db`-scoped queries — arguably correct ("revision when known")
  but could surprise.
