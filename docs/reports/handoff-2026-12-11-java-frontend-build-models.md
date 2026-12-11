# Handoff — 2026-12-11 (Java frontend depth + Maven/Gradle build models)

## What was done

Autonomous Phase 2 session on branch `feature/java-frontend`, following
`docs/development/agent-kickoff-prompt.md` and the sequencing in
`docs/decisions/next-frontend-depth.md`. Five commits:

- `7a4be64` — Java Tier 1–2 frontend (`frontends::java`, tree-sitter-java):
  symbols (class/interface/enum/record/annotation types, methods,
  constructors, fields, enum constants, annotation elements) with
  `::`-joined `Symbol::container` scopes, `package` + single-type/static/
  on-demand imports (`detailed_imports` carries the static flag), comments,
  call sites (`Callee::Method` selectors, qualified `new a.b.C()` callees),
  `semantic_model`, parse diagnostics. Wired into `strata symbols`,
  `entities`, `concepts`, `diff`, `query`. Fixture:
  `tests/fixtures/java-sample/`.
- `bf6cb77` — Java call graph (`frontends::java_project::JavaProject`):
  source roots discovered from `package` declarations, package/type index
  incl. static-import member lookup, syntax-directed resolution of
  qualified `new` callees and same-package/imported methods.
  `strata calls <file.java>` (`call_edge` facts, `java-call-graph`
  producer); `java_call_evidence` feeds concept classification.
- `cccfbd4` — Java CFG lowering (`frontends::java::cfg`): method/ctor
  bodies to CFGs — locals/params/field accesses, if/else, all loop forms,
  switch statements+expressions with `yield`, try/catch/finally/
  try-with-resources, throw/return, ternary/`&&`/`||`, synchronized,
  lambdas as separate graphs. All shared data-flow analyses run on
  `.java` via `strata dataflow` (`JAVA_CFG_ASSUMPTIONS`).
- `05b7a62` — Maven/Gradle build models (roadmap 2.4):
  `core::build::maven` (pom.xml subset over a minimal XML DOM built on
  `quick-xml` 0.42 — `${...}` interpolation, parent fallback, modules,
  four-section dependencies, profiles, build plugins, repositories) and
  `core::build::gradle` (tolerant Groovy/Kotlin DSL scanner —
  `plugins {}`/`apply plugin:`/`alias()`, string/map/opaque dependency
  notations with kind classification, repositories, `java {}` toolchain,
  `sourceSets`, tasks). `strata maven`/`strata gradle` with text +
  `--json`. Fixtures: `tests/fixtures/{maven,gradle}-sample/`.
- `1da9dad` — docs: project-status, repository-map, implementation-
  roadmap, architecture/frontend-model updated.

Phase 2F check: F1–F7 verified already implemented in prior sessions
(entity coverage, predicate vocabulary v1, concept suites, relationships,
confirm/overrides, `strata.toml` concept paths, diff participation) —
no new work needed there.

## What was inspected

- `core/src/build/{mod,cargo,cmake,meson,package_json,compile_commands}.rs`
  for build-model conventions; `cli/src/main.rs` subcommand arms.
- `docs/planning/near-term-phase-2.md` §2F for remaining concept items.
- quick-xml 0.42 vendored sources for the `BytesText`/`QName` API
  (`xml10_content`, `local_name`, `read_event_into`).

## Verification

- `cargo build`, `cargo test --workspace` (all green), `cargo clippy
  --workspace --all-targets` (0 warnings), `cargo fmt --check` clean.
- End-to-end: `strata maven`/`gradle` on fixtures (text + `--json`);
  earlier in session `symbols`/`entities`/`concepts`/`calls`/`dataflow`
  verified on the Java fixture.

## What remains / where to look

- Java gaps (documented in code assumptions): generics erasure,
  checked-exception edges, inner-class `this` capture, implicit default
  constructors (no symbol → `new T()` on ctor-less types unresolved),
  receiver-type method resolution beyond the type index.
- Maven gaps: profiles' activation conditions not evaluated;
  dependencyManagement→dependency version inheritance not resolved;
  pluginManagement excluded; no parent-POM chain beyond one level.
- Gradle gaps: not a Groovy parser — custom DSL, `ext` blocks,
  `afterEvaluate`, Kotlin scope functions outside modeled blocks ignored;
  `settings.gradle`/`libs.versions.toml` unmodeled.
- Next sequencing candidates: remaining Phase 2 items (2.2 analyses,
  2.3 storage, 2.5 plugins, 2.7 semantic fabric), or next frontend per
  landscape research (Java was the recommended order after C/C++/TS).

## Uncertainty

- `quick-xml` 0.42 API was checked against vendored sources; XML DOM is
  minimal (no attributes needed for the modeled subset — POM attributes
  are unused).
- Gradle scanner is heuristic by design; adversarial/real-world
  `build.gradle` files with heavy metaprogramming will under-parse
  silently (documented in module docs).
