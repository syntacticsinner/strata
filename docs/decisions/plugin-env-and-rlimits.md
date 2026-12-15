# Decision: Plugin Environment Scrubbing and POSIX Resource Limits

**Status:** Accepted
**Date:** 2026-12-15

## Context and forces

Roadmap 4.4 (security hardening) lists "improve plugin sandboxing" as
remaining work after the input-handling slices landed. The plugin
runtime decision ([`plugin-runtime.md`](plugin-runtime.md)) is explicit
that protocol v1 is process isolation + timeout for `trusted-local`
plugins, not a security boundary — but two cheap, real improvements
were still missing:

- **Ambient environment inheritance.** `run_plugin` spawned children
  with the full host environment, so every plugin silently received
  every secret and credential in the user's shell environment
  (`AWS_*`, `GITHUB_TOKEN`, SSH agent sockets, etc.). Even trusted-local
  plugins gain nothing from ambient secrets they never asked for, and
  any plugin bug that echoes its environment leaks them.
- **No resource limits.** The timeout bounds wall-clock time only. A
  plugin can still fork-bomb within its window, exhaust file
descriptors, or burn CPU in a way the 10s poll loop notices only
after the fact. `RLIMIT_*` gives the kernel enforcement the host poll
loop cannot.

The research note
[`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md)
recommends keeping v1 trusted-local while tightening what "trusted
local" means; a real sandbox (WASM/gVisor) remains the `sandbox-required`
tier's prerequisite and is out of scope here.

## Decision

For `trusted-local` plugin execution in `core::plugin::run_plugin`:

1. **Scrubbed environment.** Children are spawned with `env_clear()`
   plus a fixed base set — `PATH`, `HOME`, `USER`, `LOGNAME`, `LANG`,
   `LC_ALL`, `LC_CTYPE`, `TMPDIR`, `TEMP`, `TMP`, and the Windows
   variables `SYSTEMROOT`/`WINDIR` — plus two host-set markers,
   `STRATA_PLUGIN=1` and `STRATA_PLUGIN_NAME=<manifest name>`. The
   manifest gains an `env = ["NAME", ...]` list naming additional host
   environment variables to pass through (validated: non-empty, no `=`,
   no NUL). Nothing else is inherited.
2. **POSIX resource limits** (Unix only, via `CommandExt::pre_exec`):
   `RLIMIT_CPU` = timeout + 5s grace, `RLIMIT_NOFILE` = 4096,
   `RLIMIT_CORE` = 0. `libc` is added as a `cfg(unix)` dependency.
   `RLIMIT_AS`/`RLIMIT_NPROC`/`RLIMIT_FSIZE` are deliberately not set —
   address-space limits break virtual-memory-hungry runtimes (Go/Node
   reserve large VA ranges), `NPROC` is per-user and penalizes threaded
   plugins, and file-size limits break legitimate temp-file writes; the
   OOM killer remains the memory backstop.

## Alternatives considered

- **Opt-in scrubbing (`env = "inherit"` default):** rejected —
  default-deny is the point; a manifest that needs a variable declares
  it by name, which is auditable in `plugin.toml`.
- **Manifest-controlled rlimit knobs:** rejected for v1 — fixed
  conservative constants keep the manifest surface small; revisit if a
  real plugin needs different bounds.
- **Full sandbox now (wasmtime/seccomp):** rejected — heavyweight
  dependency and toolchain requirement already deferred by
  `plugin-runtime.md`; this slice only narrows what trusted-local
  plugins can *ambiently* reach, it does not make them safe against a
  malicious plugin reading the filesystem.
- **Passing the whole environment minus a denylist:** rejected —
  denylisting secrets is whack-a-mole (`NPM_TOKEN`, `DATABASE_URL`,
  cloud credential files via helper vars); allowlisting is the only
  robust direction.

## Consequences and trade-offs

- Positive: plugins no longer receive credentials they never declared;
  runaway plugins hit kernel limits instead of only the host's poll
  loop; `STRATA_PLUGIN`/`STRATA_PLUGIN_NAME` give plugins a reliable
  self-identification channel.
- Negative: a trusted-local plugin that silently depended on an
  undeclared env var breaks — the fix is adding the name to the
  manifest's `env` list, which is the intended audit trail. Scrubbing
  is per-invocation and cannot be bypassed by the plugin itself.
- Trade-off: env scrubbing is not a security boundary — a malicious
  trusted-local plugin can still read `~/.aws` directly. It reduces
  *ambient* exposure, not capability. `sandbox-required` plugins remain
  refused until a real sandbox exists.

## Evidence or research links

- [`../research/plugin-and-build-sandboxing.md`](../research/plugin-and-build-sandboxing.md) — trust-tier model this slice implements within `trusted-local`
- [`plugin-runtime.md`](plugin-runtime.md) — v1 protocol and trust levels
- Roadmap: [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) §4.4

## Assumptions and conditions

- Assumes `trusted-local` plugins are user-installed and the manifest
  `env` list is the right granularity for passthrough (whole variables,
  not `NAME=VALUE` literals).
- Unix rlimits are best-effort: `pre_exec` failures surface as spawn
  errors; non-Unix platforms get env scrubbing only.
- Revisit when `sandbox-required` plugins land (WASM decision) — env
  scrubbing and rlimits remain useful defense-in-depth there.

## Last updated

2026-12-15
