---
name: security-review
description: Security-review Rust changes and Strata trust boundaries — unsafe code, untrusted-input parsing, plugin runtime, secrets, denial-of-service on hostile input. Use when auditing Rust code, reviewing diffs touching parsers/frontends/plugins, or before releases.
argument-hint: "[scope]"
allowed-tools:
  - read
  - grep
  - glob
  - exec
permissions:
  allow:
    - Exec(cargo audit)
    - Exec(cargo deny)
    - Exec(cargo tree)
    - Exec(git diff)
    - Exec(git log)
---

Perform a focused security review of the requested scope (diff, crate, or
trust boundary). Strata's own threat model matters: it parses arbitrary
source files, runs out-of-process plugins, and models supply chains — bugs
here affect every analyzed project.

Checklist, in priority order:

1. **Secrets and credentials** — no keys/tokens in code, fixtures, docs, or
   test data; `.env*` writes are already denied by `.devin/config.json`.
2. **Unsafe code** — any `unsafe` block must have a justification comment and
   soundness argument; flag unjustified `unsafe` as high severity. Check for
   integer overflow/underflow on untrusted lengths, unchecked indexing,
   and panics reachable from parsed input.
3. **Untrusted input handling** — tree-sitter parses hostile/malformed
   files: look for unwrap/expect/panic paths on parse results, unbounded
   recursion on deeply nested syntax, allocation sized by untrusted counts,
   and missing recursion/size limits in graph traversals (`FactStore::
   reachable`, CFG lowering, call-graph resolution).
4. **Plugin trust boundary** — plugin protocol v1 runs out-of-process
   JSON-stdio plugins: verify timeout/capability enforcement
   (`core::plugin`, `docs/decisions/plugin-runtime.md`), that plugin output
   is validated before becoming facts (`plugin-payload-catalog.md` trust
   levels), and that no plugin path grants ambient fs/shell/network access.
5. **Dependencies** — `cargo audit` and `cargo deny check` (deny.toml)
   already run in CI; run them if the diff touches `Cargo.toml`/`Cargo.lock`
   or adds dependencies. Flag new deps for typosquat/malpractice risk and
   license compatibility.
6. **Diagnostics/info leaks** — error messages and `--json` envelopes
   (`strata-error/1`) should not leak absolute paths, env vars, or secrets
   inappropriately; check `core::error`.

Report each finding with severity (critical/high/medium/low), `path:line`
evidence, exploitability reasoning, and a suggested fix. Distinguish
"observed defect" from "defense-in-depth suggestion". If clean, say so
explicitly per checklist area.
