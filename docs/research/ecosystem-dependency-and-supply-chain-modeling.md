# Ecosystem, dependency, and supply-chain semantic modeling for Strata

## Question

How should Strata model software packages, dependencies, lockfiles, advisories, licenses, provenance, and supply-chain evidence without becoming a vulnerability scanner or SBOM tool?

## Context

Strata already parses build models for Makefile/Cargo/CMake/Meson/package.json, tracks variants, and plans ecosystem models in LT8. The missing contract is how package identity, dependency requirements, resolved versions, external advisories, licenses, and provenance should be represented as semantic facts.

This note checks package identity, SBOM, dependency graph, vulnerability, and supply-chain security standards/services to define Strata's boundary.

## Sources

### Package URL (PURL) / ECMA-427
- Type: Official specification
- URLs:
  - https://ecma-international.org/publications-and-standards/standards/ecma-427/
  - https://package-url.github.io/www.packageurl.org/docs/purl/specification-folder
  - https://tc54.org/purl/
- Date accessed: 2026-12-08; ECMA-427 1st edition published 2025-12-10
- Key findings:
  - PURL is a standardized URL/URI syntax for identifying software packages independently of ecosystem or distribution channel.
  - It supports SBOMs, vulnerability databases/advisories, exploitability reports, and dependency management.
  - PURL components include type, namespace, name, version, qualifiers, and subpath; type-specific definitions live outside the core syntax standard.
  - This is the right canonical package identifier candidate for Strata dependency facts.

### CycloneDX
- Type: Official specification/project documentation
- URLs:
  - https://cyclonedx.org/specification/overview/
  - https://www.cyclonedx.org/docs/1.7/json/
  - https://github.com/CycloneDX/specification
- Date accessed: 2026-12-08; CycloneDX v1.7 / ECMA-424 2nd edition December 2025
- Key findings:
  - CycloneDX is an Ecma standard for BOMs covering software, services, dependencies, vulnerabilities, cryptography, ML, hardware, and operational data.
  - It is modular/extensible and supports JSON, XML, and protobuf serializations.
  - BOMs have metadata, components, services, dependencies, relationships, annotations, and lifecycle context.
  - Useful as an import/export adapter for SBOM evidence, not as Strata's canonical dependency model.

### SPDX
- Type: Official specification/project documentation
- URLs:
  - https://spdx.github.io/spdx-spec/v3.0.1/
  - https://spdx.dev/use/specifications/
  - https://github.com/spdx/spdx-spec/
  - https://www.iso.org/standard/93810.html
- Date accessed: 2026-12-08; SPDX 3.0.1 docs; ISO/IEC 5962:2026 published 2026-12
- Key findings:
  - SPDX is an open standard for BOM information, including packages, files, snippets, build info, AI models, datasets, provenance/integrity, licenses/copyrights, vulnerabilities/quality, relationships, and lifecycle.
  - SPDX has profiles such as Core, Software, Security, Licensing, Dataset, AI, Build, Lite, and Extension.
  - Like CycloneDX, SPDX is an interchange format; Strata should map to it rather than adopt it as canonical.

### OpenSSF Scorecard
- Type: Official project documentation
- URLs:
  - http://github.com/ossf/scorecard/
  - https://scorecard.dev/
  - https://github.com/ossf/scorecard/blob/main/docs/checks.md
- Date accessed: 2026-12-08
- Key findings:
  - Scorecard assesses security heuristics such as vulnerabilities, dependency update tools, pinned dependencies, token permissions, packaging, and project maintenance.
  - Scores are aggregated heuristics with false positives/negatives; the project explicitly says it is not a definitive requirement.
  - Dependency pinning and update tooling matter for supply-chain risk, but signals must remain evidence rather than verdicts.

### deps.dev / Open Source Insights
- Type: Official documentation/API
- URLs:
  - https://docs.deps.dev/
  - https://docs.deps.dev/api/v3/index.html
  - https://github.com/google/deps.dev/blob/main/api/v3/api.proto
- Date accessed: 2026-12-08
- Key findings:
  - deps.dev indexes Cargo, Go, Maven, npm, NuGet, PyPI, RubyGems, GitHub/GitLab/Bitbucket, and OSV advisories.
  - It provides package/version metadata, licenses, resolved dependency graphs, advisories, and query APIs over HTTP/gRPC.
  - Its dependency graph represents a resolved graph for a package version, with nodes, edges, bundled deps, direct/indirect relations, and errors.
  - Useful as external evidence for package/dependency context, not canonical truth.

### OSV
- Type: Official API documentation
- URLs:
  - https://google.github.io/osv.dev/api/
  - https://google.github.io/osv.dev/quickstart/
  - https://google.github.io/osv.dev/post-v1-query/
- Date accessed: 2026-12-08
- Key findings:
  - OSV provides vulnerability queries by package/version, ecosystem, PURL, or commit hash.
  - It returns vulnerability IDs, affected ranges, fixed versions, references, and ecosystem-specific data.
  - It is a vulnerability evidence source; Strata should link advisories to resolved dependencies with provenance and confidence.

## Conclusion

### Strata should model ecosystem facts in layers

Dependency modeling should separate:

1. **Declared requirements** — what manifests/build files request (`Cargo.toml`, `package.json`, `go.mod`, `pom.xml`, etc.).
2. **Resolved dependencies** — exact versions/commits/artifacts selected by lockfiles, vendored trees, or build outputs.
3. **Package identity** — ecosystem-qualified package IDs, preferably PURL-compatible.
4. **External evidence** — advisories, licenses, SBOMs, provenance/attestations, registry metadata, and security signals.
5. **Project usage** — which local entities/modules/configurations actually depend on or invoke external packages.

These layers must not be collapsed. A declared range is not a resolved version; a resolved version is not proof of use; an advisory is not proof of exploitability.

### PURL should be the package identity boundary

Strata should use or map to PURL for external package identity because it is standardized, ecosystem-aware, and already used by SBOM/vulnerability ecosystems. Internal package/module identities can remain Strata entity keys until evidence links them to external packages.

Recommended package fact fields:

- `package_id` / PURL
- ecosystem/type and namespace/name/version qualifiers
- source: manifest, lockfile, vendor tree, SBOM, registry API, compiler/build evidence
- requirement specifier vs resolved version/commit/artifact hash
- direct/transitive/bundled relation
- confidence/provenance and extraction version
- variant/configuration applicability
- license/evidence links where known

### SBOMs are adapters, not canonical models

CycloneDX and SPDX should be import/export adapters for software inventory and supply-chain evidence. Strata can project its dependency/package facts into SBOM formats and ingest SBOMs as lower-trust external evidence. Neither should replace Strata's semantic model.

### Vulnerability and security signals are evidence, not verdicts

OSV, deps.dev, Scorecard-like checks, registry metadata, and SBOM data can power future "dependency health" or "supply-chain evidence" queries. Results must preserve:

- advisory ID/source and affected range semantics
- resolved package version actually used
- whether the dependency is direct/transitive/bundled/dev-only
- variant/platform/toolchain applicability
- confidence that the package is actually reachable or used
- provenance and retrieval time

Strata should not claim "this project is vulnerable" unless reachability, version match, and evidence are explicit. It can say "this resolved dependency matches an advisory range; reachability/use evidence is limited."

### Ecosystem coverage should be tiered

Near-term ecosystems already in build-model scope should come first: Cargo, npm/package.json, Go modules, Maven/CMake-ish Java/C++, Python packaging where present, and generic lockfile formats. Broader registries, language package managers, container images, and firmware/ML/component ecosystems are later tiers.

### Long-term opportunities

- Dependency drift and upgrade-impact analysis.
- License/provenance evidence reports.
- Reachability-aware advisory triage.
- Build/provenance attestation links.
- Ecosystem-scale dependency evolution queries.
- Cross-project package identity and vulnerability exposure research.

## Caveats and limitations

- PURL type definitions are ecosystem-specific; Strata must not assume one type covers all package identity cases.
- Lockfiles are authoritative for resolved versions only within the ecosystem/build context that produced them.
- deps.dev/OSV/SBOMs are external services/formats with coverage, freshness, licensing, and trust limitations.
- Security scores and advisories are heuristic evidence; reachability and exploitability require separate analysis.
- Vendor trees, generated dependencies, and monorepo packages blur package boundaries.
- SBOM formats are broad; importing all fields would violate Strata's focused semantic model.

## Assumptions

- Package/dependency facts will become important for variants, generated code, migration planning, and agent-facing impact analysis.
- External package identity is best represented by a standard such as PURL rather than invented Strata IDs.
- Security/supply-chain features remain optional evidence surfaces, not core verdict engines.
- Ecosystem integrations should be adapters over the canonical fact model.

## Project consequence

- Update LT8 to adopt layered dependency modeling and PURL/SBOM/advisory boundaries.
- Extend build-model planning to distinguish declared requirements from resolved lockfile/vendor facts.
- Add a future package/dependency fact family and SBOM/advisory adapter contracts.
- Add research-backlog questions for lockfile coverage, PURL mapping, SBOM import/export, and advisory evidence policy.
- Keep vulnerability scoring and exploitability out of scope until reachability and provenance contracts exist.

## Date

2026-12-08

## Related decisions

- [`../decisions/evidence-first.md`](../decisions/evidence-first.md)
- [`../decisions/no-universal-ir.md`](../decisions/no-universal-ir.md)
- [`../decisions/canonical-semantic-model.md`](../decisions/canonical-semantic-model.md)
- [`../decisions/variant-dimension.md`](../decisions/variant-dimension.md)

## Related planning documents

- [`../planning/long-term-vision.md`](../planning/long-term-vision.md)
- [`../planning/mid-term-phase-3-4.md`](../planning/mid-term-phase-3-4.md)
- [`../planning/near-term-phase-2.md`](../planning/near-term-phase-2.md)
- [`../planning/integration-contracts.md`](../planning/integration-contracts.md)
- [`../planning/research-backlog.md`](../planning/research-backlog.md)
- [`code-intelligence-interchange-schemas.md`](code-intelligence-interchange-schemas.md)
- [`temporal-knowledge-graphs-and-longitudinal-software-intelligence.md`](temporal-knowledge-graphs-and-longitudinal-software-intelligence.md)
