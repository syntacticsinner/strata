# Plugin and build-execution sandboxing options for Strata

## Question

What sandboxing or isolation model should Strata use before accepting untrusted plugins, downloaded plugins, or opt-in build-script execution?

## Context

Strata's plugin runtime v1 is process isolation plus timeout for trusted-local plugins. It is not a security boundary against malicious code. Phase 4 security hardening and any future plugin ecosystem require a deliberate trust model. The same problem applies to optional build-script evaluation and compiler/toolchain execution.

## Sources

### Wasmtime security documentation
- Type: Official documentation
- URL: https://docs.wasmtime.dev/security.html
- Date accessed: 2026-12-08
- Key findings:
  - WebAssembly is sandboxed by design: instances cannot access host memory outside linear memory, cannot make raw system calls, and interact only through explicitly imported interfaces.
  - Wasmtime implements memory isolation, guard regions, checked control transfers, WASI capability-based filesystem access, resource controls such as fuel, and defense-in-depth mitigations.
  - Wasmtime treats sandbox escapes and guest-caused host denial-of-service as security issues; host memory unsafety is always a security issue.
  - WASI follows a capability-based model: guests can access only files/directories explicitly granted.

### gVisor documentation
- Type: Official documentation
- URLs:
  - https://gvisor.dev/docs/architecture_guide/intro/
  - https://gvisor.dev/docs/architecture_guide/security/
- Date accessed: 2026-12-08
- Key findings:
  - gVisor is a userspace application kernel for running untrusted containers/workloads; it intercepts and reimplements system calls rather than passing them through to the host kernel.
  - It layers host Linux security primitives such as seccomp, namespaces, and cgroups as defense-in-depth rather than as the primary boundary.
  - gVisor is workload/container isolation, not a plugin ABI; it is heavier and more operationally complex than an in-process or WASM plugin runtime.
  - Its production guide notes performance overhead depends on workload behavior, especially I/O and networking.

### Strata plugin decision
- Type: Repository decision record
- URL: [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)
- Date accessed: 2026-12-08
- Key findings:
  - Protocol v1 uses out-of-process JSON stdio plugins with manifests, timeout, capability names, and bounded output.
  - V1 explicitly does not sandbox against a malicious plugin reading user files; plugins are trusted-local code.
  - WASM was considered and deferred because it adds a heavyweight dependency/toolchain requirement.

## Conclusion

### Recommended trust tiers

Define at least three plugin/build-execution trust levels:

1. **`trusted-local`**
   - Current protocol-v1 model: local executable, process isolation, timeout, bounded output.
   - Appropriate for first-party plugins and user-installed tools the user already trusts.
   - Must not be represented as a security boundary.

2. **`sandbox-required`**
   - Required before downloaded, community, remote, or organization-shared plugins.
   - Preferred near-term mechanism: **WebAssembly/WASmtime plugins** speaking a versioned payload protocol over WASI or a narrow host API.
   - Grant explicit capabilities only: no ambient filesystem/network/process access; provide project facts through host-mediated APIs.
   - Enforce CPU/time/memory/output limits and deterministic resource accounting.

3. **`remote-untrusted`**
   - For plugins or build executors that cannot run locally.
   - Requires service/container isolation, potentially gVisor or VM/container boundaries, network policy, and audit logging.
   - Should be deferred until there is a concrete remote-plugin use case.

### Why WASM first for sandbox-required plugins

- It provides a real capability boundary rather than relying only on process isolation.
- It fits Strata's plugin payload model: plugins can receive JSON-like facts and return structured outputs without direct filesystem access.
- Wasmtime is Rust-native, matching the core platform.
- WASI capability-based filesystem access can be minimized or omitted for pure analysis plugins.
- It avoids asking users to install containers or accept a large operational dependency for ordinary plugin use.

### Why not gVisor first

- gVisor is designed for containers/workloads, not lightweight plugin ABIs.
- It is operationally heavier and platform-dependent.
- It is better suited to build-script execution, CI workers, or remote plugin services than to `strata plugin run`.

### Build-script execution

Separate build-script execution from plugin sandboxing:

- Static build parsing remains the default.
- Optional build execution should run in a dedicated sandbox profile with explicit opt-in, network denial by default, filesystem scope limited to the project/workspace, resource limits, and auditable command records.
- For untrusted repositories, prefer container/gVisor/VM isolation over WASM because build tools are native executables.
- Never execute build scripts merely to improve analysis coverage without explicit user authorization.

## Caveats and limitations

- WASM plugins cannot directly reuse existing Python/shell plugin examples; they need a WASM component model or WASI adaptation story.
- Wasmtime adds a significant dependency and may affect binary size/build complexity.
- WASM sandboxing does not solve malicious output semantics; the host must still validate payloads and provenance.
- gVisor may be unavailable or impractical on all supported platforms.
- Container isolation alone does not provide capability-level filesystem restrictions unless combined with mounts, user namespaces, seccomp, and network policy.
- CPU/memory limits and timeouts must cover compilation/execution paths, not just plugin response time.

## Assumptions

- Strata will eventually support community or downloaded plugins.
- Build-script execution may be useful but must remain opt-in.
- The core remains Rust; Wasmtime is an acceptable dependency only when sandbox-required plugins are implemented.
- Security claims must distinguish trusted-local, sandbox-required, and remote-untrusted clearly.

## Project consequence

- Update plugin docs/contracts to use explicit trust levels.
- Keep protocol v1 trusted-local; do not market it as sandboxed.
- Add a future `sandbox-required` plugin runtime spike using Wasmtime before accepting untrusted plugins.
- Treat build-script execution as a separate security boundary from plugin execution.
- Add security research/design tasks to `mid-term-phase-3-4.md` and `long-term-vision.md`.

## Date

2026-12-08

## Related decisions

- [`../decisions/plugin-runtime.md`](../decisions/plugin-runtime.md)
- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)

## Related planning documents

- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
