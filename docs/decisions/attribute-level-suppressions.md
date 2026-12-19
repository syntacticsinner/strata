# Decision: Attribute-Level Finding Suppressions (Capability X18 remainder slice)

**Status:** Accepted
**Date:** 2026-12-19

## Context and forces

Capability X18 (workaround/suppression archaeology) landed comment-fact
mining (`strata workarounds`) and X28 landed `strata.toml`
`[[suppress]]` rules — but both are *discovery/config* surfaces: they
record or centrally configure suppressions, they do not honor the
suppression attributes authors already write on declarations. Rust's
`#[allow(dead_code)]`/`#[expect(unused)]` and Java's
`@SuppressWarnings("unused")` are the languages' own lint-suppression
vocabulary; a finding that ignores them re-reports what the author
explicitly marked intentional — the same false-positive class X28
exists to fix, arriving through the source instead of the config file.

`Symbol::attributes` + `symbol_attribute` facts (X16 slice,
2026-12-19) already persist normalized attribute texts for Rust,
Python (decorators), and Java (annotations); C/C++ extraction landed
in the same change (`c_attributes`, functions/variables only);
Go/JS/TS emit no attributes today. The open question is which attributes suppress which
Strata findings, and where the check lives.

## Decision

`core::semantic_model::suppresses_finding(attribute, rule_id)` is the
shared matcher: given one normalized attribute text and a Strata
finding `rule_id`, it returns whether the attribute suppresses that
finding. It is keyed by rule — each rule declares its per-language
suppression vocabulary via `suppression_lints_for_rule` (Rust
`allow`/`expect` lint names) and `suppression_values_for_rule`
(`@SuppressWarnings` string values). First mapping:

- `deadcode.unreachable-function` ← Rust lints `dead_code`, `unused`,
  `unused_functions` (the `unused` group contains `dead_code`); Java
  value `unused` (case-insensitive).

`core::deadcode::dead_functions` collects the suppression set from
`symbol_attribute` facts and drops matching findings — suppression
filters *findings*, it does not create entry-point roots (a suppressed
entity was never reachable anyway, so its callees' reachability is
unchanged).

## Alternatives considered

- **Treat suppression attributes as entry-point roots instead of
  filtering findings:** rejected — a root would mark the entity *and
  its callees* live, over-suppressing transitive dead code the author
  never marked.
- **Honor suppressions inside `strata.toml [[suppress]]` matching
  only:** rejected — that mechanism requires central config; source
  attributes are per-declaration and language-native, the more precise
  signal.
- **Suppress at the `strata findings` presentation layer for all
  rules:** deferred — findings from dataflow analyses carry no entity
  attribute linkage today; dead-code is the first consumer because it
  already joins `symbol_attribute` facts. The matcher is rule-keyed so
  other producers can adopt it incrementally.
- **Parse `cfg_attr`-wrapped and module/impl-inherited suppressions:**
  deferred — `cfg_attr(test, allow(dead_code))` requires evaluating
  the guard; scope-level `#[allow]` on `mod`/`impl` items does not
  propagate to member `Symbol::attributes` (only test-marker gates
  inherit). Both are recorded limitations, safe direction (under-
  suppression, never over-).

## Consequences

- `deadcode.unreachable-function` findings now respect
  `#[allow(dead_code)]`, `#[expect(...)]`, `@SuppressWarnings("unused")`,
  `[[maybe_unused]]`/`[[gnu::maybe_unused]]`, and
  `__attribute__((unused))` on the flagged entity.
- C/C++ `Symbol::attributes` extraction landed same-day
  (`frontends::c::c_attributes`, shared with `cpp`): declaration-level
  `attribute_declaration`/`attribute_specifier` children plus
  `attribute_declaration`s inside declarator wrappers; parameter-list
  attributes are excluded (they mark the parameter, not the function).
  Other C/C++ symbol kinds (types, enums, macros, namespaces) still
  record no attributes.
- New rules opt in by extending the vocabulary tables — no schema
  or fact-family change (`symbol_attribute` facts are reused).
- Known gaps (documented, safe direction): `warn`/`deny`/`forbid`
  correctly do not suppress; `cfg_attr` guards and scope-level
  attribute inheritance (`#[allow]` on `mod`/`impl`, C++ access-label
  regions) remain open; Python `# type: ignore`-style comment
  suppressions (comment facts, different surface) and JS/TS
  `eslint-disable` comments remain open; Go has no standard
  suppression attribute.
- Follow-ups: `cfg_attr` guard evaluation for suppression attributes,
  scope-level inheritance mirroring `test_gates`, additional rule
  mappings as finding producers adopt the matcher.

## Evidence or research links

- [`../planning/capability-extensions.md`](../planning/capability-extensions.md) X18 row
- [`symbol-visibility.md`](symbol-visibility.md),
  [`dead-code-entry-points.md`](dead-code-entry-points.md) — sibling
  attribute/visibility slices this builds on
- `core/src/semantic_model.rs` (`suppresses_finding`),
  `core/src/deadcode.rs` (consumer)
