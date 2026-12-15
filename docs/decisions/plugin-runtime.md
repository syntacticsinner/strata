# Decision: Out-of-Process Plugin Runtime (Protocol v1)

**Status:** Accepted
**Date:** 2026-12-08

## Context and forces

Roadmap 2.5 calls for a plugin system: "Design and implement plugin API,
implement sandboxing for plugins, create example plugins." The
architecture overview lists a "Plugin runtime — Isolated frontends,
rules, domain-specific models" and flags plugin security as an open
risk (`docs/risks-and-unknowns.md`).

Constraints:

- Plugins should be writable in any language, not just Rust — the
  project's language-agnostic goals argue against a Rust-only API.
- The host must not execute untrusted code in-process: a plugin crash
  or infinite loop must not take down `strata`.
- True sandboxing (seccomp, namespaces, WASM) is a large subsystem on
  its own; the first slice should deliver real isolation value now and
  leave stronger confinement as documented future work.

## Decision

Plugins are **separate executables** discovered via a `plugin.toml`
manifest and invoked by `strata` as child processes. They communicate
over a **versioned JSON protocol on stdin/stdout** (protocol version
1): the host writes one JSON request to the plugin's stdin, closes it,
and reads one JSON response from stdout.

### Manifest (`plugin.toml`)

```toml
name = "my-plugin"
version = "0.1.0"
protocol = 1
command = ["python3", "plugin.py"]   # argv, relative paths resolve against the plugin dir
description = "What the plugin does"
capabilities = ["ping", "echo"]      # commands the plugin claims to support
```

### Protocol v1

Request (single JSON object on stdin):

```json
{"protocol": 1, "command": "ping", "input": {},
 "context": {"project_root": "/repo", "trust_level": "trusted-local",
             "supported_payloads": ["strata-entities/1", "..."]}}
```

`context` (added 2026-12-08, roadmap 2G/G3) is optional host metadata:
`project_root`, `entity`, `variant`, `analysis_profile`,
`supported_payloads`, and `trust_level`. It is omitted entirely when
unset, so protocol-v1 consumers that ignore unknown fields are
unaffected.

Response (single JSON object on stdout):

```json
{"protocol": 1, "ok": true, "output": {"pong": true}}
```

or

```json
{"protocol": 1, "ok": false, "error": "human-readable failure"}
```

Rules:

- `protocol` must equal `PROTOCOL_VERSION` (1) in both directions;
  mismatches are errors, not silent degradation.
- `command` is a manifest-declared capability; the host does not
  interpret `input`/`output` payloads beyond optional schema checks —
  they are JSON owned by the command's definition. This keeps the
  runtime stable while command schemas evolve.
- Manifests may declare per-command specs under `[commands.<name>]`
  (added 2026-12-08): `description`, plus `input`/`output` schemas in a
  documented JSON-Schema subset (`type`, `required`, `properties`,
  `items`, `enum`; additional properties allowed). The host validates
  the request `input` before spawning and the response `output` before
  returning it; violations are protocol errors. Spec names must be a
  subset of `capabilities` when `capabilities` is non-empty.
- Exactly one request and one response per invocation; no streaming in
  v1.
- Trust levels (added 2026-12-08, roadmap 2G/G4): manifests may declare
  `trust = "trusted-local" | "sandbox-required" | "remote-untrusted"`
  (default `trusted-local`). Only `trusted-local` plugins execute;
  `sandbox-required` and `remote-untrusted` are refused with a trust
  error because the host provides process isolation only — no sandbox.
  Remote plugins are not accepted until sandboxing exists
  (see `docs/research/plugin-and-build-sandboxing.md`).

### Host guarantees (v1)

- Process isolation: a plugin runs as a child process; crashes and
  non-zero exits surface as `PluginError`s.
- Timeout: the host kills the child after a caller-supplied deadline
  (default 10s, `--timeout` override).
- stderr is captured (bounded) and included in error reports.
- The child environment is scrubbed to a small base set plus
  manifest-declared `env` passthrough names, with `STRATA_PLUGIN` /
  `STRATA_PLUGIN_NAME` markers set by the host; on Unix, children run
  under `RLIMIT_CPU`/`RLIMIT_NOFILE`/`RLIMIT_CORE` bounds (added
  2026-12-15 — see
  [`plugin-env-and-rlimits.md`](plugin-env-and-rlimits.md)). This
  narrows ambient authority and runaway resource use; it is still not
  confinement against a malicious plugin.

### CLI surface

- `strata plugin list <dir>` — discover `plugin.toml` manifests in
  immediate subdirectories and print name/version/protocol/command.
- `strata plugin run <dir> <command> [--input file.json] [--timeout secs]`
  — invoke one plugin and print the decoded response.

### Example plugin

`plugins/echo/` ships a minimal Python plugin implementing `ping` and
`echo`, demonstrating that plugins need not be Rust.

## Alternatives considered

- **In-process dynamic libraries (`libloading`/dylib plugins):**
  rejected — Rust ABI instability across compiler versions, no crash
  isolation, and no language choice for plugin authors. Revisit only if
  process startup cost becomes measurable.
- **WASM sandbox (wasmtime):** rejected for v1 — a new heavyweight
  dependency and toolchain requirement; the decision record for plugin
  security already flags sandboxing as open, and process isolation +
  timeout delivers the first increment. A future decision can layer
  WASM behind the same protocol.
- **LSP-style persistent server / JSON-RPC:** rejected for v1 — one
  request/response per invocation is sufficient for batch analyses and
  keeps the host trivially simple; streaming can be added as protocol
  v2 without breaking v1.
- **Plugins as Rust traits compiled into strata:** rejected — defeats
  the purpose (third-party extensibility) and couples plugin releases
  to strata releases.

## Consequences and trade-offs

- Positive: language-agnostic plugins, crash isolation, simple stable
  protocol, testable with shell scripts.
- Negative: process spawn cost per invocation; no incremental/streaming
  protocol; "sandboxing" is isolation + timeout, not a security
  boundary against a malicious plugin reading the user's files — v1
  plugins are trusted-local-code, documented as such.
- `input`/`output` payload semantics remain command-defined; the
  manifest schema subset covers shape checking only (no references,
  composition, or format assertions).

### Strata entity payloads (added 2026-12-08)

Command payloads can carry serialized strata entities. The canonical
payload is the **`strata-entities/1` document** produced by
`strata concepts <dir> --export <file.json>`:

```json
{"schema": "strata-entities/1", "profiles": [...], "classifications": [...]}
```

`profiles` are `core::concepts::EntityProfile`s (entity ref, language
display name, doc, full in-scope source text, symbol kinds, build-stage
evidence, call-graph `calls`/`called_by`, generated/entry-point flags,
and `location`); `classifications` are `core::concepts::Classification`s
(concept name/version, verdict, full evidence items, provenance). The
underlying types (`semantic_model`, `concepts`, `scan::Language`,
`fact_store::Provenance`) derive serde `Serialize`/`Deserialize`, so the
document round-trips. Plugins receive it verbatim as request `input`
via `strata plugin run <dir> <command> --input <file.json>` — the
protocol itself is unchanged. `plugins/classify-report` is the
reference consumer (`summarize` counts verdicts per concept;
`navigate` looks up an entity profile by id for concept-to-code
drill-down).

## Evidence or research links

- Roadmap: [`../development/implementation-roadmap.md`](../development/implementation-roadmap.md) §2.5
- Architecture: [`../architecture/overview.md`](../architecture/overview.md) (plugin runtime, security)
- Risks: [`../risks-and-unknowns.md`](../risks-and-unknowns.md) (plugin security)
- Prior art surveyed: [`../research/prior-art-open-source-projects.md`](../research/prior-art-open-source-projects.md)

## Assumptions and conditions

- Assumes plugins are discovered per-invocation (no daemon); revisit if
  plugin startup cost matters for large repositories.
- Revisit sandboxing strength before accepting plugins from
  untrusted sources; v1 is for first-party and user-installed plugins.

## Last updated

2026-12-15 (env scrubbing + POSIX rlimits per plugin-env-and-rlimits; earlier: request context + trust levels; strata-entities/1 payload format + classify-report example)
