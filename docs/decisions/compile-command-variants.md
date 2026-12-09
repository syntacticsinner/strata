# Decision: Compile-Command-Driven Preprocessor Variants

**Status:** Accepted
**Date:** 2026-12-09

## Context and forces

`compile_commands.json` databases record the exact compiler invocation
per translation unit — including `-D` defines, `-U` undefines, include
dirs, and `-std` — parsed by `core::build::compile_commands`. The C/C++
preprocessor-variant machinery (`c::preproc`) currently derives fact
variants *syntactically*: every `#ifdef X`/`defined(X)` contributes an
`X` feature atom regardless of what the build actually defines. Roadmap
2.1/2.4 lists "compile-command-driven variants" as remaining C++/variant
work.

## Decision

First slice: for `strata dataflow` on `.c`/`.h`/`.cpp`/`.cc`/`.cxx`/
`.hpp`/`.hh`/`.hxx`, discover the file's `compile_commands.json` entry
and evaluate preprocessor conditions against its `-D`/`-U` defines:

- `compile_commands::find_for_file` walks the file's ancestor
  directories (bounded, stopping at `.git`) probing
  `<dir>/compile_commands.json` then `<dir>/build/compile_commands.json`,
  parses the first database found, and returns the first entry whose
  `resolved_file` matches the target.
- `CompileEntry` gains `undefines` (`-U` args); the effective define set
  is define macro names (text before `=`) minus undefine names.
- `c::preproc` gains a defines-aware evaluation pass: `Cond::Atom`s
  naming a defined macro simplify to true before atom lowering, so
  `#ifdef FOO` under `-DFOO` imposes no constraint and `#ifndef FOO`
  becomes unsatisfiable (`c:if:false`). Unknown macros, `||`/`!`
  compounds, and unparsed expressions keep the existing opaque-atom
  encoding.
- `CFile`/`CppFile` expose `variant_for_with_defines`, and
  `c::cfg`/`cpp::cfg` expose `function_graphs_with_defines`; the plain
  `variant_for`/`function_graphs_with_variants` APIs are unchanged
  (empty define set).
- The CFG content cache key incorporates the sorted define set so
  define-driven variant changes cannot serve stale graphs.
- `strata calls` applies the same defines to C/C++ call-edge variants:
  `CProject`/`CppProject` gain `call_graph_with_defines` taking a
  per-file macro-set map, `cli::calls` resolves each loaded file's
  `compile_commands.json` entry, and the call-graph `--cache` key
  fingerprints every discoverable database under the project roots.
- Concept classification entity variants (`cli::concepts::
  entity_variants`) resolve C/C++ function entities against the file's
  compile-command defines the same way, so `concept_classification`
  facts drop satisfied preprocessor atoms.
- `strata entities` tags C/C++ `symbol`/`import` facts with the same
  per-declaration preprocessor variants (via `CFile`/`CppFile::
  node_for_range` + `variant_for[_with_defines]`), conjoined with the
  invocation `--variant`; the `semantic_entity` file anchor stays under
  the invocation variant.
- `CProject`/`CppProject` quoted-`#include` resolution consults the
  including file's `CompileEntry::include_directories()` (`-I`/
  `-isystem`/`-iquote`, resolved against the entry's working
  directory) after the including-file directory and before the
  ancestor/`include` heuristics.
- When a database entry applies, fact provenance records an assumption
  naming the database path; the first matching entry wins when several
  translation units share a file.

## Approximations

- `#if X` treats a defined `X` as true regardless of the macro's
  replacement value (`-DX=0` still satisfies `#if X`) — consistent with
  the existing bare-identifier≈`defined(X)` approximation.
- `-D` values are not modeled beyond definedness; `-U` removes the name.
- Compile-command `include_dirs` keep argv order but do not preserve
  the `-iquote` vs `-I`/`-isystem` distinction; quoted-include
  resolution searches them as one list after the including-file
  directory. `#include <...>` system headers are still never resolved.
- `strata entities` applies the same defines to C/C++ declaration and
  import facts; Go entity facts carry the file's `//go:build`/filename
  variant and Rust entity facts carry `#[cfg]`/`#![cfg]` variants
  (including the `semantic_entity` file anchor for file-level gates).
  JavaScript/TypeScript/Python entity facts keep their existing
  (largely agnostic) tagging.

## Consequences

Facts produced under a compile command carry fewer, more accurate
variant atoms: regions the build provably compiles or excludes stop
emitting spurious constraints, and `strata facts --variant` queries
match the recorded configuration more often. The change is additive —
files without a discoverable database behave exactly as before.
