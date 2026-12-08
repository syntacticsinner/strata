# Real-world open-source projects as Strata corpus targets

## Question

Which large, important, widely used open-source projects should Strata use as real-world corpus/benchmark targets — matching the "real-project corpus" testing strategy in [`../development/testing.md`](../development/testing.md) and giving the roadmap concrete scale milestones?

## Context

Strata's testing plan calls for a "diverse, versioned corpus of real projects and configurations" measuring parse coverage, semantic coverage, false-positive rates, runtime/memory, and incremental update cost.
The roadmap has no concrete corpus yet.
This note surveys flagship open-source projects suitable as corpus entries — large enough to stress the system, representative of real ecosystems, and diverse in language/build-system mix — with approximate sizes, build systems, and why each is a good (or bad) Strata target.
Line counts are approximate (tokei/cloc/OctoCounts methodology varies); treat as order-of-magnitude.

## Sources

### OctoCounts repository measurements
- Type: Measurement service
- URLs: https://octocounts.com/github/torvalds/linux, https://octocounts.com/github/kubernetes/kubernetes, https://octocounts.com/github/mozilla-firefox/firefox, https://octocounts.com/github/microsoft/vscode, https://octocounts.com/github/rust-lang/rust, https://octocounts.com/github/django/django, https://octocounts.com/github/dotnet/runtime, https://octocounts.com/github/thunderbird/thunderbird-desktop, https://octocounts.com/compare/rust-vs-go
- Date accessed: 2026-12-06
- Key findings: tokei 15.0.0 counts excluding tests/docs/generated dirs, pinned commits.
  - Linux ~32.9M code lines (C 60.5%, 90k files, 51 languages); Firefox/mozilla-central ~25.1M (JS 28.9% / C++ 23.2% / Rust 11.6% / C 10.5% per OpenHub); Kubernetes ~4.05M (Go 67%); VS Code ~2.83M (TypeScript 83.5%); rust-lang/rust ~2.79M (Rust 76.7%); golang/go ~2.2M (Go 91%); Django ~407k (Python 32%, rest mostly localization data); dotnet/runtime ~5.05M (C# 49.5%, C++/C ~30%); thunderbird-desktop ~6.56M (Rust 57.7%).

### Phoronix / Linux Kernel coverage
- Type: News / measurement
- URLs: https://www.phoronix.com/news/Linux-7.2-43-Million-Lines, https://ostechnix.com/linux-kernel-7-2-43-million-lines-of-code/
- Date accessed: 2026-12-06
- Key findings: Linux 7.2 tree ~43.9M total lines (cloc) / ~42.6M tokei; ~33M code lines. Kbuild + per-arch Kconfig/Makefile fragments — the canonical stress test for build-model parsing and `#[cfg]`-analog conditional compilation (Kconfig/`#ifdef`).

### repo-stats GitHub monorepo measurements
- Type: Measurement dataset
- URL: https://stacey-gammon.github.io/repo-stats/
- Date accessed: 2026-12-06
- Key findings: openjdk/jdk ~6.06M LOC (Java 5.2M); arangodb ~4.96M (C++ 3.8M); aosp-mirror platform_frameworks_base ~3.6M (Java); nodejs/node ~2.7M (C++ 1.64M); elasticsearch ~2.27M (Java); TypeScript repo ~2.2M; hadoop ~1.9M; flink ~1.4M.

### OpenHub language breakdowns
- Type: Measurement service
- URLs: https://openhub.net/p/thunderbird/analyses/latest/languages_summary, https://openhub.net/p/firefox/analyses/latest/languages_summary, https://openhub.net/p/dotnet-runtime/analyses/latest/languages_summary
- Date accessed: 2026-12-06
- Key findings: Thunderbird (comm-central) ~7.1M code lines — Rust 60%, JavaScript 12%, C++ 10%, C 10%; Firefox ~37.2M code lines — JS 29%, C++ 24%, Rust 12%, C 10%, HTML 11%; .NET runtime ~12.6M code lines — C# 77%, C++ 12%, C 6%.

### Proton open-source repositories
- Type: Repository documentation
- URLs: https://github.com/protonmail/webclients, https://github.com/protonmail/clients, https://github.com/ProtonVPN/python-proton-vpn-api-core, https://github.com/ProtonVPN/ios-mac-app
- Date accessed: 2026-12-06
- Key findings: `ProtonMail/WebClients` — GPLv3 pnpm-workspace monorepo hosting ~9 web apps (Mail, Calendar, Drive, VPN, Pass) in TypeScript/React with shared packages; `.nvmrc`+`.node-version`+`engines`+`packageManager` pin toolchain.
  - `ProtonMail/clients` — newer monorepo grouping by product→platform (Android/Kotlin, Apple/Swift, Rust, PHP, Python, CMake, Starlark, Nix).
  - `python-proton-vpn-api-core` — Python facade + Rust core (`proton-vpn-platform`) via PyO3 — a genuine cross-language FFI boundary.
  - `ios-mac-app` — Swift/ObjC/Metal app with SwiftPM + git-submodule vendored deps.

## Conclusion

### Corpus design principles

1. **Pin commits.** Every corpus entry needs an exact commit SHA (OctoCounts-style) so results are reproducible; Strata already assumes revision-pinned snapshots for `strata diff`.
2. **Tier by size.** Match corpus tiers to roadmap phases: small fixtures for CI, medium projects for integration tests, flagship projects for milestone-scale validation.
3. **Prefer messy realism.** Generated code, vendored deps, macros, multiple languages, and complex build systems are features, not bugs — they exercise the semantic fabric and variant dimensions.
4. **License is fine.** Corpus entries are analyzed, not redistributed; GPL/LGPL/AGPL sources are acceptable for local analysis (note: AGPL tools like MongoDB-adjacent repos may have usage implications for *running* their build scripts — Strata analyzes statically anyway).
5. **Expect dedup work.** Large projects vendor dependencies; corpus tooling should exclude or tag `vendor/`, `node_modules/`, `third_party/` consistently.

### Tier A — small/medium projects (CI-friendly, per-language sanity)

| Project | Language(s) | Approx. size | Build | Why |
|---|---|---|---|---|
| ripgrep / fd / bat (BurntSushi) | Rust | ~50–150k each | Cargo | Canonical well-structured Rust; fast to scan |
| uv / ruff (Astral) | Rust (+Python tests) | ~200–500k | Cargo/maturin | Modern Rust at scale, Python-facing |
| tokio / serde / clap repos | Rust | ~100–400k | Cargo workspace | Real workspace + feature-flag variants |
| go/analysis examples, cobra, viper | Go | ~50–300k | go.mod | Idiomatic Go module layout |
| CPython `Lib/` subset, pytest, httpx | Python | ~100–500k | setuptools/pyproject | Real-world Python packaging variety |
| esbuild, vite, vitest | TS/JS | ~100–400k | npm/pnpm + native (Go/Rust) | TS + polyglot native tooling |
| smaller Django/Flask apps, httpie | Python | ~50–200k | pip/poetry | Web-app Python conventions |

### Tier B — flagship projects per ecosystem (milestone-scale)

| Project | Primary langs | Approx. code LOC | Build system | Strata relevance |
|---|---|---|---|---|
| **Linux kernel** (torvalds/linux) | C 60%, asm, Kconfig, DTS, scripts | ~33M (43M total) | Kbuild + Kconfig + per-arch Makefiles | Ultimate stress test: `#ifdef`/Kconfig ≈ variant dimension on overdrive; sparse checkout subsets possible (e.g., `kernel/`, `drivers/tty/`) |
| **LLVM/Clang** (llvm/llvm-project) | C++ ~90%+, TableGen, LLVM IR | ~8–19M | CMake + TableGen + LLVM IR codegen | C/C++ Tier-3/4 target; TableGen is heavy generated-code modeling |
| **Chromium** (chromium/chromium) | C++, JS/TS, Mojo?, Python tools | ~30M total | GN + Ninja + depot_tools | Largest C++ monorepo; GN build model ≈ new frontend family |
| **Firefox** (mozilla-firefox/firefox, mozilla-central) | JS 29%, C++ 24%, Rust 12%, C 10%, HTML 11% | ~25–37M | mach (Python) + moz.build | Cross-language flagship: JS+Rust+C++ interop (WebIDL bindings = generated code) |
| **Firefox forks note:** comm-central | same as above | ~7M | same | Thunderbird shares Firefox's platform code — good "two products, one platform" test |
| **Kubernetes** (kubernetes/kubernetes) | Go 67%, YAML, Proto, Shell | ~4M | Make + go modules + codegen (deepcopy, openapi, protobuf) | Excellent Go target; massive generated code (`zz_generated.*`, `generated.pb.go` ~70k-line files) tests artifact tracking |
| **.NET runtime** (dotnet/runtime) | C# 50–77%, C++/C ~30%, TS bits | ~5–12.6M | CMake + MSBuild/NuGet + Arcade SDK | C# flagship (future frontend); mixed native/managed boundary |
| **OpenJDK** (openjdk/jdk) | Java 86% | ~6M | make + configure + jtreg | Java flagship; annotation processors, module system (JPMS) |
| **GitLab** (gitlab-org/gitlab) | Ruby, Vue/TS, Go, Python | ~2–3M+ | GDK/Compose + Yarn + Bundler + Go | Polyglot product monorepo; Ruby+JS+Go coverage in one repo |
| **VS Code** (microsoft/vscode) | TypeScript 83.5%, CSS, JSON, some Rust | ~2.8M | npm + gulp/esbuild + Electron | The TypeScript flagship; extension host architecture |
| **TypeScript** (microsoft/TypeScript) | TS/JS (compiler now Go-native in v7) | ~2.2M | hereby/npm | Meta: Strata analyzing the compiler of the language it parses; TS 5.x JS codebase still dominant in tree |
| **Node.js** (nodejs/node) | C++ 61%, JS ~39% | ~2.7M | configure + gyp/meson + node-gyp | C++ core + JS stdlib boundary; N-API |
| **Apache projects** (Kafka/Spark/Flink/Elastic/Hadoop) | Java/Scala 90%+ | 1.4–2.3M each | Maven/Gradle/SBT + codegen | JVM ecosystem flagship set; Scala coverage |
| **Godot Engine** (godotengine/godot) | C++ ~90%+, GDScript/C# | ~4.1M | SCons + custom | Game-engine C++; GDScript adds language |
| **TensorFlow / PyTorch** | C++ core + Python API | ~5M (TF) | Bazel / CMake+setup.py | Python↔C++ FFI boundary via pybind11 — cross-language workflow test |
| **Bitcoin Core** (bitcoin/bitcoin) | C++ ~80%, Python test | ~1M | autotools/CMake + depends | Consensus-critical C++; fuzzing harnesses |
| **PostgreSQL** (postgresql/postgres) | C ~95%+ | ~1.6M | autotools/meson + Perl codegen | Database C codebase; heavy macro/preprocessor use |
| **curl / FFmpeg / Redis / Envoy / ClickHouse** | C or C++ | 0.5–3M each | autotools/cmake/meson/bazel | Focused single-domain C/C++ systems projects |
| **ProtonMail/WebClients** | TS/React ~90%+ | ~1M+ (est.) | pnpm workspaces + vite + GraphQL codegen | The user's example: modern TS monorepo, `.nvmrc`/`.node-version`/`engines`/`packageManager` version signals — exercises `core::versions` |
| **ProtonMail/clients** | Kotlin, Rust, Swift, PHP, Python, CMake, Starlark, Nix | multi-100k | Gradle composite + SwiftPM + Cargo + CMake | Multi-platform monorepo; Starlark/Bazel-flavored build files |
| **python-proton-vpn-api-core + proton-vpn-platform** | Python + Rust (PyO3) | ~100–300k | maturin/setuptools + Cargo | Real cross-language FFI boundary — Strata's workflow-model test case |
| **thunderbird-desktop** (GitHub mirror of comm-central) | Rust 58%, JS 12%, C++ 10%, C 10% | ~6.6M | mach + moz.build (same as Firefox) | The user's example: Rust+JS+C++ polyglot; hg→git mirror considerations for `strata diff` revisions |
| **ProtonVPN/ios-mac-app** | Swift, ObjC, Metal | ~200–500k | SwiftPM + xcodeproj + git submodules | Apple-platform language coverage (future Swift frontend) |
| **Android (AOSP)** | Java/Kotlin/C++ mixed, ~millions | 100M+ (subset needed) | Soong/Blueprint + repo tool | Too big for full-corpus; use per-project slices (e.g., platform_frameworks_base ~3.6M Java) |
| **Blender** | C/C++ core + Python API | ~2–3M | CMake + Make | Python-as-scripting-layer inside C++ app — cross-language modeling |
| **QEMU / Xen / FreeBSD src** | C | 2.8M (FreeBSD) | autotools/custom | Systems C at scale |

### Tier C — cross-language monorepos (highest strategic value for Strata)

These exercise the actual mission — cross-language semantic fabric — better than any single-language project:

1. **mozilla-firefox/firefox (mozilla-central)** — JS+HTML+Rust+C++ in one tree, WebIDL-generated bindings, mach build. ~25–37M LOC. The single best "does Strata scale and stay coherent" test.
2. **ProtonMail/WebClients** — TS monorepo with 9 products sharing packages; pnpm workspace = build-graph challenge; version signals everywhere (`engines`, `.nvmrc`, `packageManager`).
3. **ProtonMail/clients** — product→platform matrix (Android/Kotlin, Apple/Swift, Rust core, PHP, Python, CMake) — tests variant/config modeling across platforms.
4. **TensorFlow / PyTorch** — C++ compute core + Python user API via pybind11; generated protobuf code; Bazel/CMake.
5. **nodejs/node** — C++ runtime + JS standard library; N-API boundary.
6. **dotnet/runtime** — managed C# + native C++/C interop, MSBuild/CMake hybrid.
7. **Blender / Godot** — native engine + scripting language (Python/GDScript/C#).
8. **Kubernetes** — Go + YAML/Proto manifests + deep codegen pipeline (deepcopy/openapi/protobuf).

### Suggested corpus milestones (mapped to roadmap)

- **Phase 2 frontend work:** each new frontend gets one Tier-B flagship of its language (Rust→rust-lang/rust or tokio; Go→kubernetes/kubernetes or a mid-size Go service; C/C++→PostgreSQL or Redis first, LLVM later; JS/TS→VS Code or a Next.js app; Java→Apache Kafka or a Spring service; Python→CPython Lib or Django).
- **Semantic fabric / variant validation (2.7):** Firefox or Thunderbird (multi-language + generated bindings), Kubernetes (codegen + variants), Linux kernel subset (Kconfig/`#ifdef` as extreme variants).
- **Scale/performance validation (2.3 storage, incremental):** Linux kernel (largest feasible), Chromium/Firefox, OpenJDK.
- **Cross-language workflow modeling:** Proton VPN Python↔Rust (PyO3), TensorFlow/PyTorch pybind11, Firefox WebIDL.
- **Build-model breadth:** Linux (Kbuild), Chromium (GN), LLVM (CMake+TableGen), Kubernetes (Make+codegen), VS Code (npm/gulp), OpenJDK (make), Android slice (Soong), Bazel-based repos (Angular, TensorFlow, gRPC).

### Caveats and limitations

- LOC figures vary by counter (tokei vs cloc vs scc) and exclusion rules; all numbers are approximate snapshots pinned to late-2026 commits and will drift.
- Very large repos (Linux, Chromium, Android) may exceed practical per-run budgets initially; plan subset/sparse-checkout strategies rather than full-tree scans.
- Some projects (ProtonMail/clients, Thunderbird) have non-Git or mirror-based histories — `strata diff` needs git-style revisions; hg mirrors and GitHub mirrors need pinning strategy.
- Build-system coverage in Strata is currently Makefile+Cargo.toml+CMakeLists.txt subset; most flagship targets need new build frontends first — corpus readiness is gated on build-model work, not just frontends.
- Generated-code density varies enormously (Kubernetes ~40% test code; kernel has massive per-arch duplication); corpus metrics must distinguish hand-written vs generated vs vendored.

## Assumptions

- Corpus entries are analyzed locally; redistribution/licensing of analysis *results* is a separate question (GPL analysis output is fine for internal use).
- "Important" = large user/developer base, longevity, ecosystem representativeness.
- Line counts from OctoCounts/OpenHub/repo-stats are directionally accurate (±10%) for planning.

## Project consequence

- Gives `docs/development/testing.md`'s open question ("Corpus selection: Which projects?") a concrete candidate list organized by tier.
- Suggests corpus entries should record: pinned commit, language breakdown, build system, generated-code fraction, license — matching `SemanticSnapshot` provenance fields.
- Reinforces build-model frontends (Kbuild, GN, Bazel, npm, Maven/Gradle, autotools) as gating work for flagship corpus targets.
- The user's named examples (Linux, Thunderbird, Proton) all check out as strong candidates — Linux = ultimate scale/variant stress, Thunderbird = Rust+JS+C++ polyglot at ~7M LOC, Proton WebClients = modern TS monorepo with clean version signals.

## Date

2026-12-06

## Related decisions

- [`decisions/sample-project.md`](../decisions/sample-project.md) — fixture selection precedent; corpus is its large-scale counterpart
- [`decisions/variant-dimension.md`](../decisions/variant-dimension.md) — Linux Kconfig/`#ifdef` and multi-platform monorepos are extreme variant test cases
- [`research/prior-art-open-source-projects.md`](prior-art-open-source-projects.md) — companion research on comparable analysis systems
- [`research/programming-language-landscape.md`](programming-language-landscape.md) — language usage data informing which ecosystems deserve flagship targets
