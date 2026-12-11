# Agent Session — Audit Follow-ups + Canonical BuildProject (2B/B1)

Autonomous `work`/`large` session continuing from
`agent-session-2026-12-11-tsconfig-pass-registry.md`. Two planned
workstreams: (1) resolve open findings from the 2026-12-11 session-batch
audit, (2) implement roadmap 2B's canonical `BuildProject` layer including
the AUDIT-BUILD-002 provenance question. Both landed; all PRs CI-green and
merged to `main`.

## Landed

- **PR #248** `673ebf6` — audit-fix batch:
  - AUDIT-BUILD-001: `strip_jsonc`/`strip_trailing_commas` in
    `core::build::tsconfig` rewritten to copy bytes verbatim (all JSONC
    delimiters are ASCII; multi-byte UTF-8 preserved); regression test
    `preserves_non_ascii_utf8`.
  - AUDIT-CONCEPT-001: `cli::concepts::apply_overrides` routes
    downgrading/weakening overrides to `counterevidence`/`relation_notes`
    instead of `supporting`; regression test
    `override_downgrade_records_relation_note_not_supporting`.
- **PR #249** `c15199d` — canonical build model (2B/B1) + AUDIT-BUILD-002:
  - New `core::build::project` module: `BuildProject`, `BuildUnit`,
    `CanonicalTarget`/`CanonicalTargetKind`, `BuildEdge`/`EdgeKind`,
    `CanonicalPackage`/`PackageKind`/`PackageSource`, `BuildCommand`,
    `VariantSource`/`VariantDimension`, `BuildProjectKind`,
    `BUILD_MODEL_SCHEMA_VERSION`; deterministic serialization, native
    details preserved in `extensions`.
  - `lower_*` projections for all seven decision-scoped surfaces:
    Makefile, Cargo.toml, CMakeLists.txt, CMakePresets.json, meson.build,
    package.json, compile_commands.json; `BuildProject::merge` combines
    manifests under a root with id-dedup.
  - `strata build-model <path> [--json]` CLI command (text summary +
    serialized model).
  - AUDIT-BUILD-002 resolved via `TsConfig::field_sources` — per-field
    originating config file recorded through `extends` merges so
    consumers resolve inherited relative paths against the correct
    directory (recorded-not-rebased, per the audit's first option).
  - `docs/decisions/canonical-build-model.md` status Proposed → Accepted.

## Cadence artifacts

- **Audit:** deferred — trigger is every 3–5 completed roadmap items
  within a phase; this session landed one bounded increment (2B/B1) plus
  audit fixes. Cumulative since the 2026-12-11 session-batch audit:
  #248 + #249 ≈ 2 items. Next session-batch audit should run once the
  count reaches 3–5 or at the next phase boundary.
- **Decision:** `canonical-build-model.md` marked Accepted with an
  implementation note (no new record needed — the decision already
  existed as Proposed).
- **Docs freshness:** `repository-map.md`, `project-status.md`,
  `implementation-roadmap.md`, `near-term-phase-2.md`, findings index,
  and the audit report all updated in the same PRs.

## Notable mid-course notes

- The 2B work was briefly uncommitted on `main` at session resume;
  `feat/canonical-build-project` was branched before committing, so no
  history issue resulted. Worth checking `git branch --show-current`
  before large uncommitted work accumulates.
- `core::passes::PASSES`-style duplication did not recur; the canonical
  module references native model types directly rather than re-deriving
  registries.

## Deferred / remaining

- Maven/Gradle `lower_*` projections — outside the decision's seven-surface
  table; add when a consumer needs cross-build-system queries over JVM
  manifests.
- Fact-family persistence for `BuildProject` (decision §4) — the model is
  CLI/serialization-only so far; concepts/variants/generated-artifact
  consumers still read native models.
- B5 build-diagnostics persistence — parsers report diagnostics in the
  model's `diagnostics` field but nothing persists them as facts yet.
- tsconfig `field_sources` covers path-bearing fields recorded during
  merge; consumers that resolve `include`/`files`/`compilerOptions`
  relative paths must use the provenance map (documented in module docs).

## Next session should start with

Earliest incomplete phase item: continue 2B acceptance criteria — the
remaining gap is **concept profiles consuming canonical build targets**
(2B acceptance: "Concept profiles can consume canonical build targets
rather than Makefile-only evidence") and/or B5 diagnostics-as-facts. Then
2C frontend depth per `docs/planning/near-term-phase-2.md`.
