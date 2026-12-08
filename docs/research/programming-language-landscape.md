# Programming language landscape for Strata

## Question

What are the most relevant programming languages for Strata — both the languages the platform itself is written in and the languages its frontends must analyze — and for each: which features matter for static analysis, which versions are current and commonly deployed, and what does a typical project in that language look like?

## Context

Strata is a cross-language software-understanding platform. Two language questions matter:

1. **Implementation languages** — decided in [`decisions/core-platform-language.md`](../decisions/core-platform-language.md): Rust for the core platform, C++ for compiler integrations, Python for research prototypes, TypeScript for optional UI, SQL for storage queries. We need current version/feature context to pin toolchains and assess integration surfaces.
2. **Analyzed languages (frontend targets)** — the tiered frontend model ([`architecture/frontend-model.md`](../architecture/frontend-model.md)) leaves "frontend prioritization" as an open question. Rust, Python, and Go frontends exist; C/C++, JavaScript/TypeScript, and Java are the obvious next candidates. This research informs that prioritization and the version-detection work already in `core::versions`.

## Sources

### Stack Overflow Developer Survey 2025
- Type: Survey
- URL: https://survey.stackoverflow.co/2025/technology
- Date accessed: 2026-12-06
- Version: Survey fielded May–June 2025, ~49k respondents
- Key findings: JavaScript 66%, HTML/CSS 62%, SQL 59%, Python ~58% (up 7pp YoY), Bash/Shell ~49% by "have used"; Rust ~14% and most-admired language (72%).

### JetBrains Developer Ecosystem Survey 2025
- Type: Survey
- URL: https://devecosystem-2025.jetbrains.com/ and https://blog.jetbrains.com/research/2025/10/state-of-developer-ecosystem-2025/
- Date accessed: 2026-12-06
- Version: Survey fielded April–June 2025, 24,534 developers
- Key findings: Primary languages — Python 35%, Java 33%, JavaScript 26%, TypeScript 22%, HTML/CSS 16%, SQL 16%, C# 12%, C++ 11%, PHP 9%, Kotlin 8%, Go 8%, Shell 6%, C 5%, Rust 4%, Dart 3%, Swift 2%, Scala 2%, Ruby 2%. Languages most wanted next: Go 11%, Rust 10%, Python 7%, Kotlin 6%, TypeScript 5%.

### Rust releases and editions
- Type: Official documentation / release notes
- URLs: https://doc.rust-lang.org/stable/releases.html, https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/, https://endoflife.date/rust
- Date accessed: 2026-12-06
- Key findings: Latest stable 1.100.1 (2026-11-27); 6-week release cadence; Rust 2024 Edition stabilized in 1.85.0 (2025-02-20). Editions: 2015, 2018, 2021, 2024.

### Python release schedule and PyPI download stats
- Type: Official documentation / telemetry
- URLs: https://peps.python.org/pep-0790/, https://devguide.python.org/versions/, https://git.afpy.org/mdk/python-versions, https://konstin.github.io/ci-stats-uv/
- Date accessed: 2026-12-06
- Key findings: Latest 3.15.2 (2026-10-25); annual October feature releases; 3.14 bugfix, 3.13/3.12/3.11/3.10 security. PyPI download share (Nov 2026): 3.12 ~37%, 3.11 ~16%, 3.13 ~16%, 3.14 ~12%, 3.15 ~1%, 3.10 ~7%, 3.9 ~5%.

### Go releases and module telemetry
- Type: Official documentation / telemetry
- URLs: https://go.dev/doc/devel/release, https://go.dev/dl/, https://telemetry.go.dev/config
- Date accessed: 2026-12-06
- Key findings: Latest 1.27.4 (2026-11-10); major releases ~Feb/Aug each year; each major supported until two newer majors exist. `go` directive in go.mod sets per-module language version; `toolchain` directive can select newer toolchains.

### C++ standard status
- Type: Reference documentation / standards body
- URLs: https://cppreference.com/cpp/compiler_support/23, https://clang.llvm.org/cxx_status, https://en.wikipedia.org/wiki/C%2B%2B23
- Date accessed: 2026-12-06
- Key findings: Current standard is C++23 = ISO/IEC 14882:2024 (published Oct 2024). C++26 in development (Clang `-std=c++2c`, GCC experimental). Compiler support partial: GCC ~98% core language, Clang ~88%, MSVC ~21% core but ~94% STL.

### TypeScript and Node.js releases
- Type: Release notes / registry
- URLs: https://github.com/microsoft/TypeScript/releases, https://www.npmjs.com/package/typescript, https://nodejs.org/en/about/previous-releases
- Date accessed: 2026-12-06
- Key findings: TypeScript 7.0.2 stable (2026-07-08) — compiler rewritten in Go, ~8–12× faster builds; no stable programmatic API until 7.1 (RC 2026-12-04). TS 6.0 (JS-based) remains in use by tooling until 7.1 API lands. Node: 26.x Active LTS ('Lithium', EOL Apr 2029), 24.x/22.x Maintenance LTS.

### Java releases
- Type: Vendor documentation
- URLs: https://www.oracle.com/java/technologies/downloads/, https://javaalmanac.io/jdk/
- Date accessed: 2026-12-06
- Key findings: Latest feature release JDK 27 (2026-09-15); latest LTS JDK 25 (2025-09-16, supported to ~2030); still-supported LTS: 21, 17, 11, 8. Feature releases every 6 months; LTS every ~2 years.

### State of JavaScript 2025
- Type: Survey
- URL: https://2025.stateofjs.com/en-US/libraries and /front-end-frameworks
- Date accessed: 2026-12-06
- Key findings: React most-used front-end framework (~84%); Next.js ~59% but polarizing; Vite most-loved build tool (~84%); webpack declining. Average respondent has used only ~2.6 front-end frameworks.

### Tree-sitter grammar ecosystem
- Type: Documentation / registry
- URLs: https://docs.tree-sitter-language-pack.xberg.io/languages/, https://github.com/marsam/tree-sitter-grammars
- Date accessed: 2026-12-06
- Key findings: 426+ languages in tree-sitter-language-pack; 700+ grammars cataloged. Coverage is broad for Tier-1 syntax parsing across nearly all languages Strata might target.

## Conclusion

### Language landscape (what Strata will encounter)

By usage surveys, the languages Strata is most likely to encounter in real repositories, in rough order: JavaScript/TypeScript, Python, Java, C#, C/C++, PHP, Kotlin, Go, Rust, plus a long tail (Ruby, Swift, Scala, Dart, C, shell). Strata's existing frontends (Rust, Python, Go) cover important but minority-share languages; the largest coverage gaps by usage are JavaScript/TypeScript, Java, and C/C++.

### Per-language findings

#### Rust (implementation + frontend target)

- **Current version:** 1.100.1 stable (2026-11-27); releases every 6 weeks; ~75% of users track stable.
- **Versions in the wild:** Editions 2015/2018/2021/2024 (2024 stable since Rust 1.85, Feb 2025). `rust-version` (MSRV) field in Cargo.toml is set by only ~7–14% of crates; edition is the more reliable version signal. `rust-toolchain.toml` pins toolchain/channel per project.
- **Features relevant to analysis:** crates/modules with `mod`/`use` trees, generics, traits (incl. associated types), macros (`macro_rules!`, proc-macros, `macro` 2.0), `#[cfg]` attributes (already modeled by `core::cfgexpr`/`core::variant`), async/await, unsafe blocks, closures, const generics, build scripts (`build.rs`) that generate code.
- **Typical project:** Cargo workspace — `Cargo.toml` (workspace + members), `Cargo.lock`, `src/lib.rs`/`src/main.rs`, `tests/`, `benches/`, `examples/`, `build.rs` for crates needing codegen; heavy users: CLI tools, systems software, libraries. Deps on crates.io (serde, tokio, clap dominate).
- **Strata status:** Frontend exists (Tier 1–3-lite): tree-sitter parsing, module tree, use-path resolution, call graph, CFG data-flow. Gaps: no type info, no proc-macro expansion, no build-script/generated-code modeling, no trait resolution.

#### Python (implementation + frontend target)

- **Current version:** 3.15.2 (Oct 2026); annual October feature releases (PEP 602 cadence); ~5 years support per release.
- **Versions in the wild:** PyPI downloads Nov 2026 — 3.12 ~37%, 3.11 ~16%, 3.13 ~16%, 3.14 ~12% and climbing, 3.15 ~1%. `requires-python` in pyproject.toml is the version signal; legacy `setup.py` still widespread. `.python-version` (pyenv), `requires-python`, tox/CI matrices declare versions.
- **Features relevant to analysis:** dynamic typing with gradual type hints (PEP 484, `typing` module), decorators, context managers, generators/coroutines/async, dataclasses, `__init__.py` package semantics, relative imports, dynamic `importlib`/`__import__`, exec/eval, C extensions. No compile step; "build model" = packaging metadata + entry points.
- **Typical project:** `pyproject.toml` (PEP 621, setuptools/hatch/flit backend) or legacy `setup.py`/`requirements.txt`; `src/` or flat layout; `pyproject`-based envs managed by pip/uv/poetry/pipenv/conda; lockfiles `uv.lock`/`poetry.lock`/`requirements.txt` pins; tests in `tests/`; scripts/CLIs via console-scripts entry points.
- **Strata status:** Frontend exists (Tier 1–2): tree-sitter parsing, module discovery, import/call-graph resolution, CFG data-flow. Gaps: dynamic dispatch, `self` attribute tracking, star imports, import-time side effects, third-party stubs (`.pyi`, typeshed).

#### Go (frontend target; candidate for tooling)

- **Current version:** 1.27.4 (Nov 2026); feature releases ~Feb/Aug; each major supported until two newer majors exist.
- **Versions in the wild:** `go` directive in `go.mod` sets per-module language version (semver-ish `1.N`); `toolchain` directive selects toolchain. Older `go 1.16`–`1.21` directives still common in the wild; generics require `go >= 1.18`. GOPATH mode is effectively dead — modules are universal (87%+ per JetBrains).
- **Features relevant to analysis:** static typing, structural interfaces (implicit satisfaction), goroutines/channels/select, methods with receivers, generics (1.18+), `//go:` directives and `//go:generate`, cgo, build tags (`//go:build`), vendoring (`vendor/`), internal package visibility rules, single-binary deployment.
- **Typical project:** `go.mod`/`go.sum`, `cmd/<tool>/main.go` + `internal/` + `pkg/` layout, `Makefile` thin wrapper, CI via GitHub Actions; deps via module proxy.
- **Strata status:** Frontend exists (Tier 1–2 + CFG data-flow): tree-sitter parsing, go.mod discovery, import/call-graph incl. method expressions, full CFG lowering for all four data-flow analyses. Gaps: interface satisfaction/dispatch, generics instantiation, cgo, build-tag variants.

#### C / C++ (frontend target; CMake already parsed)

- **Current standard:** C++23 = ISO/IEC 14882:2024 (Oct 2024); C++26 in progress (Clang `-std=c++2c`, GCC experimental). C standard: C17 common, C23 partially adopted.
- **Versions in the wild:** No manifest-level version; signals are `-std=` flags, `CMAKE_CXX_STANDARD`, `_MSC_VER`/`__GNUC__`/`__cplusplus` macros, CI matrices. Projects routinely support multiple standards (C++17 baseline, C++20/23 opt-in) and multiple compilers (GCC/Clang/MSVC) — strong argument for the variant dimension.
- **Features relevant to analysis:** templates (heavy metaprogramming, SFINAE/constraints), macros/preprocessor (the dominant "generated code" mechanism), headers + include graphs, namespaces, RAII, overloads, lambdas, modules (C++20, slow adoption), exceptions, undefined-behavior-heavy semantics. C: pointers, preprocessor, `_Generic`, atomics.
- **Typical project:** `CMakeLists.txt` + `Makefile`/`configure`/`meson`/Bazel; `src/`+`include/` layout; `compile_commands.json` (compile DB) is the key machine-readable artifact — it carries exact per-file flags, defines, include paths, and std version. Deps via vcpkg/conan/system packages.
- **Strata status:** `core::cmake` parses a CMakeLists.txt subset; no C/C++ frontend yet. Tree-sitter-c/cpp exist (quality varies); real semantics need clang tooling (libTooling/libclang) — aligns with the "C++ adapters" plan in the architecture.

#### JavaScript / TypeScript (frontend target; biggest coverage gap)

- **Current versions:** ECMAScript yearly editions (ES2025 current shipping; ES2026 lib types in TS 7.1 RC). Node.js 26.x Active LTS ('Lithium', EOL Apr 2029), 24.x/22.x Maintenance. TypeScript 7.0.2 stable (Jul 2026, Go-native compiler ~8–12× faster); TS 6.0 JS-based still used by embedding tools until the 7.1 API ships.
- **Versions in the wild:** `package.json` `engines`, `.nvmrc`/`.node-version`/`volta`/`mise` pin Node; `tsconfig.json` `target`/`lib` pin JS/TS level; TS version pinned per-project via devDependency (`typescript: ~5.x` extremely common — TS 5.x still dominates installed base even though 7.x is latest).
- **Features relevant to analysis:** dynamic JS (prototype chain, `this`, closures, event loop) + optional static TS types (structural, generics, decorators, `import type`); modules ESM/CJS duality (`import`/`require`, `exports`/`main`), JSX/TSX, bundlers (Vite dominant, webpack declining, esbuild/rolldown), heavy codegen (transpilation, SWC/esbuild, protobuf/thrift generated code), `any`/type erasure.
- **Typical project:** `package.json` + lockfile (`package-lock.json`/`pnpm-lock.yaml`/`yarn.lock`/`bun.lockb`), `src/` + `tsconfig.json`, framework-driven (React ~84% usage, Vue ~52%, Angular ~48%; Next.js ~59% meta-framework), tests colocated or `tests/`, monorepos via workspaces/npm/pnpm/turbo/nx.
- **Strata status:** No frontend. `strata versions` already detects `.nvmrc`/`.node-version`. Note the TS 7.x API churn: programmatic compiler API consumers may be pinned to TS 5/6 for a while — tree-sitter + own semantic layer may be the pragmatic Tier 1–2 path; the official `typescript` package API is the Tier 3 option.

#### Java (frontend target)

- **Current version:** JDK 27 feature release (Sep 2026); JDK 25 LTS (Sep 2025, ~2030 support); still-supported LTS 21/17/11/8. Feature releases every 6 months.
- **Versions in the wild:** `pom.xml`/`build.gradle` `maven.compiler.release`/`source`/`target` or `java.toolchain`; `.sdkmanrc`/`.java-version`; enterprise codebases skew to LTS (17/21 dominant).
- **Features relevant to analysis:** static typing, single-inheritance + interfaces, generics + erasure, annotations + annotation processors (heavy codegen), records/sealed classes/pattern matching (modern), checked exceptions, reflection, JNI, Spring ecosystem conventions (DI, `@Component`, proxies — big Tier-5 surface).
- **Typical project:** Maven (`pom.xml`, `src/main/java`, `target/`) or Gradle (`build.gradle[.kts]`, `src/main/java`); enterprise monorepos common; deps via Maven Central/Gradle plugins.
- **Strata status:** No frontend. tree-sitter-java exists; semantic fidelity realistically needs javac-based extraction (compiler plugin or `com.sun.source` API) or JavaParser — same "compiler integration" pattern as C++.

#### Long tail (lower priority, document for completeness)

JetBrains 2025 primary-language shares: C# 12%, PHP 9%, Kotlin 8%, C 5%, Swift 2%, Scala 2%, Ruby 2%, Dart 3%. All have tree-sitter grammars; all have compiler/toolchain ecosystems for deeper tiers (Roslyn for C#, kotlinc for Kotlin, swiftc, php-parser, scalac, dart analyze, CRuby/YARV). None justified as near-term frontends given existing coverage; revisit if user demand emerges.

### Cross-cutting observations

- **Version signals are heterogeneous.** Rust uses edition+`rust-version`+toolchain files; Python uses `requires-python`; Go uses the `go` directive; JS/TS uses engines/tsconfig; Java uses compiler release/target; C/C++ has no manifest version at all (flags + macros).
  - `core::versions` already covers the first four families partially — extending to `package.json`, `pom.xml`, `build.gradle`, `.tool-versions`, `.ruby-version`, `.swift-version`, `global.json` (.NET) is cheap, high-value work.
- **Variants are unavoidable.** C/C++ (std version × compiler × OS), Rust (`#[cfg]` + features), JS (CJS/ESM, Node versions), Python (version-dependent syntax like `match`, 3.10+), Go (build tags). The variant dimension decision is well-aligned with reality.
- **Build models vary wildly.** Cargo/go.mod/pyproject are declarative manifests; C/C++ needs `compile_commands.json` plus CMake; JS needs package.json+lockfile semantics; Java needs pom/gradle. The build-model service will need per-ecosystem frontends, not one IR.
- **Tree-sitter gives cheap Tier 1 everywhere** (426+ grammars), but Tier 3+ requires per-language compiler ecosystems: rust-analyzer/Rust compiler internals, CPython `ast`/`symtable` or `ty`, go/types+gopls, clang/libTooling, TypeScript compiler API, javac/JavaParser, Roslyn. This validates the "multiple parsing strategies" and "compiler integrations" design.
- **Frontend priority signal:** by usage, the biggest gaps are JavaScript/TypeScript (~48% combined primary-language share across surveys), Java (~33%), and C/C++ (~16% combined). Go has the highest "want to adopt" share (11%) alongside Rust (10%), supporting continued Go investment. C/C++ pairs naturally with the existing CMake parser.

## Caveats and limitations

- Survey data is self-selected and skewed toward JetBrains/Stack Overflow audiences; absolute percentages vary between surveys (e.g., Python 35% JetBrains vs ~58% SO "have used" measure different questions).
- PyPI download share ≠ installed base (excludes system packages, vendored code, containers).
- "Latest" versions move fast; all version numbers are as of 2026-12-06 and will age — treat as order-of-magnitude/current-state, not pins.
- TypeScript 7.x toolchain transition is in-flight; ecosystem API stability unresolved as of this writing.
- Long-tail languages were not researched in depth; their version data is omitted deliberately.
- C#/.NET version specifics (e.g., exact C# 14/.NET 10 details) were not verified in this pass.

## Assumptions

- Strata's goal remains broad repository coverage; frontend priority should weight real-world usage.
- Compiler-ecosystem integrations (rust-analyzer, clang, javac, tsc, go/types) remain acceptable Tier-3+ mechanisms per the architecture.
- Version numbers cited are accurate as of access date; minor revisions will drift.

## Project consequence

- **Frontend prioritization:** suggests JavaScript/TypeScript, Java, and C/C++ as the highest-value next frontends after the existing Rust/Python/Go set; C/C++ has a head start via `core::cmake`.
- **Version detection:** extend `core::versions` to `package.json`/`engines`, `tsconfig.json`, `pom.xml`/`build.gradle`, `global.json`, `.tool-versions`, `.ruby-version`, `.swift-version`, `Cargo.toml` edition/rust-version (partially done), `go.mod` (done), `pyproject` requires-python (done).
- **Variant model:** real-world evidence strongly supports configuration variants (language version, std/edition, OS, features, build tags, CJS/ESM).
- **Docs:** this note should be linked from `architecture/frontend-model.md` (open question: frontend prioritization) and tracked in `docs/project-status.md`.
- **Decision records:** no new decision required; this informs the open "frontend prioritization" question rather than settling it.

## Date

2026-12-06

## Related decisions

- [`decisions/core-platform-language.md`](../decisions/core-platform-language.md) — implementation-language split this research contextualizes
- [`decisions/variant-dimension.md`](../decisions/variant-dimension.md) — variant model validated by per-ecosystem version/config signals
- [`decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md) — frontend lowering target unaffected, but new frontends must conform
