# Decision: Symbol Visibility Vocabulary (Capability X19 first slice)

**Status:** Accepted
**Date:** 2026-12-19

## Context and forces

Capability X19 (public API/ABI surface per variant) and the X2
dead-code false-positive class "public library API never called
internally" both need to know which symbols are reachable from outside
the analyzed call graph. `Symbol` carried no visibility information —
the `dead-code-entry-points` decision explicitly deferred
visibility/attribute-aware roots because the schema persisted neither.

Attributes landed first (2026-12-19, `Symbol::attributes` +
`symbol_attribute` facts); visibility is the sibling slice. The open
question is the vocabulary: each language expresses visibility
differently (Rust `pub`/`pub(crate)`, Java access modifiers, Go
name-case export rules, JS/TS `export` + TS accessibility modifiers,
C/C++ `static` linkage, Python underscore convention), and several
languages have *defaults* that are importable/linkable/global rather
than private.

## Decision

`Symbol::visibility: Option<String>` records a **canonical**
vocabulary — `public`, `protected`, `package`, `restricted`,
`private` — normalized by each frontend, `None` when the language has
no visibility concept for the symbol or the frontend does not model
it. `strata entities` emits `symbol_visibility` facts
(`entity_id`/`visibility`/`file_path`/`position`) for symbols where
the frontend records one.

Per-language extraction (first slice):

- **Rust:** `visibility_modifier` child → `pub` = `public`,
  `pub(crate)`/`pub(super)`/`pub(in path)` = `restricted`, absent =
  `private` (Rust's default is unambiguously private).
- **Java:** explicit `public`/`private`/`protected` modifier tokens →
  same values; absent → JLS default — `public` inside interfaces and
  annotation types and for enum constants (implicitly `public static
  final`), `package` for class/enum/record members, nested types, and
  top-level types (amended 2026-12-19 — defaults now modeled).
- **Go:** spec name-case rule — capitalized = `public`, lowercase =
  `package`, applied uniformly to funcs, methods, types, fields, vars.
- **JS:** `export_statement` ancestor (through declaration wrappers
  only, so nested declarations inside an exported function do not
  inherit) → `public`; else `None`.
- **TS:** explicit accessibility modifiers win, then the shared JS
  export climb; `modifiers` wrapper and bare keyword tokens both
  recognized.
- **C/C++:** `static` storage class at non-class scope → `private`
  (file-local linkage); inside a class/struct/union body, members
  take the access label in effect at their position — last
  `access_specifier` preceding the member, defaulting to the
  class-key rule (`class` → `private`, `struct`/`union` → `public`;
  amended 2026-12-19 — access labels now modeled). Default `extern`
  linkage → `None`.
- **Python:** `_`-prefixed names → `private`; else `None`.

**Deliberately unrecorded:** C/C++ default extern linkage, Python
non-underscore module members, and non-exported JS/TS declarations.
All are importable/linkable/global *by default* — recording `public`
would make every declaration an entry-point root and blind
reachability analyses; recording `private` would be equally wrong for
scripts. `None` means "no visibility signal", never "private".

**Consumer:** `core::deadcode::dead_functions` treats
`symbol_visibility` facts with `public`/`protected` as entry-point
roots alongside `main`/test markers — shrinking the documented
"public API consumed externally" false-positive class. `restricted`,
`package`, `private`, and absent visibility stay subject to
reachability.

## Alternatives considered

- **Raw written visibility text (`pub(crate)`, `@VisibleForTesting`,
  …) instead of a canonical vocabulary:** rejected — consumers
  (`deadcode`, future X19 API-surface queries) would each need
  per-language interpretation of an open-ended string set; the
  canonical vocabulary keeps the fact store language-agnostic while
  `Symbol::visibility`'s doc records the per-language mapping.
- **Recording `public` for importable-by-default languages
  (C/C++ extern, Python module members, JS scripts):** rejected —
  see "deliberately unrecorded" above; it converts the analysis into
  noise in the safe direction's opposite (everything live).
- **Visibility as another `symbol_attribute` payload field or a
  `visibility:`-prefixed pseudo-attribute:** rejected — visibility is
  not syntactic attribute text; a dedicated fact family keeps
  `symbol_attribute` semantics clean and mirrors the X16 slice.
- **Field on `Fact::Symbol` instead of a new fact family:** rejected
  for the same reason as `symbol_attribute` — ~40 construction-site
  churn for an optional, sparsely-populated property.

## Consequences

- `SEMANTIC_SCHEMA_VERSION` 6→7, `CACHE_FORMAT_VERSION` 12→13.
- Known gaps (documented, safe direction): member-visibility
  inheritance beyond the immediate type context (e.g. Java
  interface members inherited by implementing classes, C++
  `using`-introduced members) is not modeled; Go method visibility
  follows the method name, not the receiver's; `pub` inside a
  private module still records `public` (over-approximation — safe
  for dead-code); C++ `friend` declarations and access specifiers
  on `enum class` bodies are not specially handled.
- Follow-ups: member-visibility inheritance, `pub use` re-export
  surface (Rust `Use` symbols), per-variant `strata api` diffs.
