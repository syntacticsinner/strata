# Agent Session Report — 2026-12-06 (Python call graph + concept evidence)

Second autonomous session via [`../development/agent-kickoff-prompt.md`](../development/agent-kickoff-prompt.md), continuing from the [phase-2 kickoff report](agent-session-2026-12-06.md). Three increments landed on `main`.

## What was done

### PR #18 — Python call graph (`f3fef3b`)

- `python::PythonFile::imports` — structured `import`/`from`-import extraction (absolute, `as` aliases, relative `from .`/`..`, wildcard detection); `python::PythonFile::call_sites` — per-function call extraction with `FunctionCalls::container` scope qualifiers (`Class`, `Class::method`)
- `python_project::PythonProject` — discovers `.py` files under the script's directory as a dotted module map (`pkg/mod.py` → `pkg.mod`, `__init__.py` → package), resolves import bindings, builds a `CallGraph` reusing the shared `CallEdge`/`CallGraph` types (moved `Callee`/`CallSite`/`FunctionCalls` to `model.rs`)
- `strata calls <script.py>` — dispatches on extension; `call_edge` facts under `python-call-graph` producer with documented assumptions
- Resolution subset: same-file functions, `from X import f`, `import mod`/`mod.func`, `pkg.mod.func`, `self.`/`cls.` methods, `Class.method`. Unresolved (recorded): stdlib/external modules, star imports, dynamic imports, class constructors, arbitrary receivers, class-body calls
- First Python increment of roadmap 2.1

### PR #19 — Python call evidence in concept profiles (`7d6f87d`)

- `cli::concepts::python_call_evidence` — groups `.py` files by parent directory, loads one `PythonProject` per directory (the `sys.path` approximation), merges resolved edges into `calls`/`called_by` profile fields alongside Rust
- Closes the "Python calls unused by concept classification" gap; fixture classifications unchanged

### PR #20 — `CalledBy` predicate in `data-transformer` v3 (`3e1828d`)

- New supporting `Any([CalledBy("report"|"pipeline"|"driver"|"main"|"entry")])` predicate — entities invoked by pipeline/report/entry-point drivers get reverse call-graph evidence
- Concept bumped v2 → v3; stale comments/assumptions updated; fixture verdicts verified unchanged

## Verification

- `cargo test --workspace`, `cargo clippy --all-targets`, `cargo fmt`: clean after each PR
- CI green on all three PRs; all squash-merged
- 14 new unit tests (import/call-site extraction, module discovery, absolute/relative/alias/star-import bindings, cross-file/method/self-call resolution, profile evidence, `CalledBy` evaluation); manual `strata calls` run on a temp multi-file Python project resolved all expected edges

## What remains / suggested next increments

- **2.1:** Tier 4+ (type information, build variants) for Rust/Python; additional language frontends; concept definitions still in-code, not versioned data files
- **2.2:** more analyses (available expressions, use-def chains, dead-store detection consumer of liveness); Python CFG/data-flow
- **2.3:** storage improvements (graph indexes, content-addressed caching, incremental invalidation)
- **2.4:** CMake or deeper Cargo semantics (patches, profiles, workspace inheritance, `required-features`)
- **2.5/2.6:** plugin system, CLI export/import, configuration management
- Call-graph consumers beyond `Calls`/`CalledBy` (e.g. reachability queries over `call_edge` facts)

## Known limitations introduced

- Python call graph treats the script's directory as one module namespace — a `sys.path` approximation; nested-directory projects get per-directory projects whose evidence is unioned (may over-resolve vs. any single runtime `sys.path`)
- Python entities: nested functions inside methods get `Class::method::nested` ids; same-named functions in different scopes can collide in `(file, name)` profile keys (pre-existing keying limitation, now reachable via Python)
- `CalledBy` patterns are caller-name heuristics; unresolved calls still provide no evidence
