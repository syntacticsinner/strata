# WASM runtime and ABI options for sandbox-required Strata plugins

## Question

For Strata's `sandbox-required` plugin trust tier (community/downloaded
plugins that must not run with ambient host access), which WebAssembly
runtime and plugin ABI should the spike target — embedded Wasmtime with
core WASM + WASI, the Component Model, an Extism-style manifest/host-function
ABI, or a non-Wasmtime engine (Wasmer, WasmEdge, wasmCloud, Spin)?

## Context

[`plugin-and-build-sandboxing.md`](plugin-and-build-sandboxing.md)
(2026-12-08) established the three-tier trust model and recommended
WASM/WASmtime for `sandbox-required` plugins, deferring the choice
because Wasmtime "adds a heavyweight dependency." Since then the WASM
ecosystem moved: WASI 0.3 shipped and is on a release train, and
Wasmtime's Component Model async support is on by default. The
`plugin-payload-catalog` decision (Proposed) names WASM/WASmtime as the
candidate but does not pin the ABI. This note supplies the runtime/ABI
evidence for that spike and for a future runtime decision record.

## Sources

### Wasmtime releases and WASI support
- Type: Official documentation / release notes
- URLs:
  - https://github.com/bytecodealliance/wasmtime/releases (checked 2026-12-19)
  - https://component-model.bytecodealliance.org/running-components/wasmtime.html
- Date accessed: 2026-12-19
- Key findings:
  - Current stable line is v51.x (v51.0.2 released 2026-12-17); monthly
    major releases with an LTS line every 12 releases supported for 24
    months — an unusual, explicit stability commitment for embedding.
  - Wasmtime 46+ implements WASI 0.3.0 with Component Model async
    (`async func`, `stream<T>`, `future<T>`) enabled by default;
    `wasmtime run`/`serve` handle 0.3 and 0.2 components without extra
    flags. WASI 0.3 is on a ~2-month patch cadence (0.3.0 2026-06-11,
    0.3.1 2026-08-11, 0.3.2 2026-10-13) with six stable proposals
    (cli, clocks, filesystem, http, random, sockets).
  - Wasmtime is the reference implementation of the Component Model.
  - Security posture is active, not theoretical: the 2026-10-19
    coordinated releases fixed multiple advisories including
    critical-rated Cranelift codegen bugs across all supported lines.
    Embedding Wasmtime means tracking a monthly security cadence.

### Server-side WASM runtime landscape (2026)
- Type: Technical survey article (secondary; cross-checked against vendor docs)
- URL: https://revisit.tech/blog/server-side-webassembly-in-2026-revisit-wasmtime-wasmedge-and-wasmer-before-you-run-another-customer-plug-in/
- Date accessed: 2026-12-19
- Key findings:
  - Wasmtime: reference Component Model + WASI implementation; natural
    choice for embedding in a Rust service; standards-first.
  - WasmEdge (CNCF Sandbox): C++ runtime, AOT + lazy JIT, large plugin
    ecosystem incl. WASI-NN; Component Model support "still being
    completed" — weaker fit for a typed plugin ABI.
  - Wasmer (MIT): multiple compiler backends, WASIX POSIX-like
    extensions, package registry, 2026 focus on running whole programs
    (e.g. Python) — suits "run an existing binary," not small typed
    plugins.
  - wazero (Go), WAMR, V8-WASM exist; Extism is a *framework* over an
    engine, Spin/wasmCloud are *platforms*.

### Extism plugin ABI (prior art)
- Type: Official documentation
- URLs:
  - https://extism.org/docs/concepts/manifest/
  - https://extism.org/docs/concepts/host-functions/
  - https://extism.org/docs/concepts/plug-in/
  - https://extism.org/docs/concepts/configuration/
- Date accessed: 2026-12-19
- Key findings:
  - Extism plugins are WASM modules described by a JSON manifest:
    wasm source (`path`/`data`/`url` + optional `headers`/`method`),
    recommended `sha256` hash, `memory.max_pages`, and WASI enablement.
    Structurally the same shape as Strata's `plugin.toml` +
    content-addressed plugin dir.
  - Host Functions are the capability mechanism: host-injected imports
    callable from the plugin — "selectively imbue plug-ins with the
    capabilities and APIs of your application." This is the direct
    analogue of Strata's payload protocol: instead of filesystem/network
    WASI, the host exposes `strata-entities/1`-style typed calls.
  - PDKs exist for many languages (Rust, Go, JS/TS, Python, Ruby, etc.) —
    evidence that a WASM plugin ABI can stay language-agnostic, matching
    the plugin-runtime decision's "any language" constraint.
  - WASI is opt-in per plugin (`with_wasi`), not ambient — the same
    posture Strata needs (deny-by-default capabilities).

### wasmCloud / Spin (platform layer, not runtime)
- Type: Official documentation
- URLs: https://wasmcloud.com/docs/runtime/, https://wasmcloud.com/docs/faq/
- Date accessed: 2026-12-19
- Key findings: wasmCloud embeds Wasmtime and adds scheduling,
  distribution, capability providers, NATS, Kubernetes — a platform,
  not an embeddable plugin ABI for a CLI tool. Confirms the layering:
  engine (Wasmtime) < framework (Extism) < platform (wasmCloud/Spin).
  Strata needs the engine-plus-thin-ABI layer, not a platform.

## Conclusion

1. **Runtime: embed Wasmtime.** It is the Rust-native reference
   implementation, has an explicit monthly-release + 24-month-LTS
   cadence, and is the only option aligned with "embed a sandbox in a
   Rust CLI." Wasmer/WasmEdge solve different problems (whole-program
   execution, edge workloads); wasmCloud/Spin are platforms Strata
   does not need.
2. **ABI: start with core WASM modules + a narrow host-function
   interface, Extism-style; treat the Component Model as optional
   later.** Rationale:
   - Strata's plugin contract is request/response over typed JSON
     payloads (`strata-entities/1`, `strata-facts/1`, …). A single
     exported `call(input) -> output` function over linear memory (or
     the component-model `canon` lift/lower of the same shape) covers
     protocol v1 semantics without adopting component-world plumbing.
   - Extism demonstrates the pattern works across many languages with
     PDKs and manifest+hash+memory-limits — directly transferable
     design precedent for a `sandbox-required` manifest section
     (wasm artifact hash, `max_pages`, WASI deny-by-default).
   - WASI 0.3/component-model-async maturity (default-on since
     Wasmtime 46) means the upgrade path is real, not speculative — but
     v1 sandbox plugins need none of it: deny all WASI, expose only
     host functions.
   - Fuel/epoch and `Store` limits in Wasmtime cover CPU/memory/output
     bounding; the existing timeout/capability-enforcement code ports
     to per-call limits.
3. **Security operations are part of the choice.** Wasmtime ships
   security fixes monthly across supported lines; adopting it for
   `sandbox-required` means a documented update policy (pin minor,
   track advisories) — record this in the runtime decision rather than
   treating the dependency as inert.
4. **Plugin fact provenance is already contracted.** The
   `plugin-payload-catalog` Proposed decision specifies
   `SourceKind::Plugin`, `plugin:<name>` producer, certainty reset,
   `trust:` assumption tags, and host-side payload validation — the
   external evidence (Extism manifest hashes, WASI deny-by-default)
   confirms the shape; no further external research is needed. The
   remaining work is accepting that decision and building the spike.

## Caveats and limitations

- Secondary-source claims about Wasmer/WasmEdge/wasmCloud were
  cross-checked only at documentation level, not by embedding each;
  the recommendation rests on Wasmtime's reference-implementation status
  and Rust fit, which are primary-source facts.
- Extism is precedent for the *pattern*, not a dependency candidate —
  Strata should not adopt Extism itself (it wraps an engine and adds
  its own ABI opinions); cite it for manifest/host-function design.
- WASI 0.3's two-month patch cadence means "WASI 0.3" is a moving
  target; pin the WIT version used at spike time.
- Wasmtime security history (Oct 2026 critical Cranelift advisories)
  cuts both ways: active maintenance is good, but it proves sandbox
  escapes happen — `sandbox-required` must never be marketed as
  stronger than "capability-limited WASM with a patched runtime."

## Assumptions

- `sandbox-required` plugins remain optional; trusted-local protocol v1
  stays the default and is unaffected.
- Plugin authors can target WASM via PDKs or `cargo build --target
  wasm32-wasip2` (or equivalent); language coverage is a spike question.
- Strata's core stays Rust, making the Wasmtime crate embedding natural.

## Project consequence

- Update the `plugin-payload-catalog` Proposed decision (or a follow-up
  runtime decision) to pin: **Wasmtime embed, core-WASM module +
  single-call ABI, Extism-style manifest (artifact hash, memory cap,
  WASI denied), host functions as the only capability channel**;
  Component Model/WASI 0.3 deferred until a concrete need.
- Add a Wasmtime version-pinning + advisory-tracking note to the
  security model before the spike merges.
- Backlog rows for plugin trust levels, runtime choice, and plugin-fact
  provenance can move to Answered (conclusions recorded; decision
  acceptance remains a human call).

## Date

2026-12-19

## Related decisions

- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)
  (protocol v1, trusted-local)
- [`../decisions/plugin-payload-catalog.md`](../decisions/plugin-payload-catalog.md)
  (Proposed — trust taxonomy + plugin-fact provenance)
- [`../decisions/plugin-env-and-rlimits.md`](../decisions/plugin-env-and-rlimits.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)

## Related planning documents

- [`../research/plugin-and-build-sandboxing.md`](plugin-and-build-sandboxing.md)
  — the three-tier trust model this note specializes
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
  — plugin/execution question rows
