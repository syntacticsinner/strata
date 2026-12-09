# Project Dreaming: From Understanding to Far-Future Possibilities

**Date:** 2026-12-09
**Type:** Exploratory report (not a roadmap, decision record, or commitment)
**Scope:** Whole-repository exploration of what Strata could become beyond its current Phase 2 trajectory

## 1. Executive summary

**The project's apparent core.** Strata is a software-understanding platform: a Rust workspace (`strata-core`, `strata-frontends`, `strata-cli`) that builds typed, provenance-carrying facts about source code, build systems, and their configurations, stores them in SQLite with variants and uncertainty, and exposes them through CLI queries, analyses, concept classification, and a first plugin runtime. Its Phase 1 vertical slice is complete and Phase 2 expansion is underway. Its most distinctive commitments are *evidence-first* reasoning, *multiple connected representations* rather than a universal IR, *configuration variants* as first-class dimensions, and *explicit unknowns* as legitimate results.

**The most important possibilities discovered.** The exploration surfaced one dominant theme: Strata's deepest asset is not any particular analysis but its **epistemic infrastructure** — a versioned, provenance-bearing, configuration-aware account of what is known, inferred, and unknown about software. Several far-future directions flow from that single asset:

- **Institutional semantic memory** — a persistent, evidence-cited memory layer for human teams and coding agents, so understanding accumulates instead of being re-derived each session.
- **The map of ignorance** — productizing "unknown is a result" into navigable cartography of what a system does *not* explain, which almost no existing tool treats as a first-class output.
- **Digital paleontology** — point-in-time semantic capsules that preserve not just bits (git already does that) but the *interpretation* of dead or legacy systems, parallel to digital-preservation strategy.
- **The semantic referee** — evidence-backed equivalence and change-impact claims for large migrations and AI-assisted refactors, extending metamorphic/differential testing ideas already in the glossary.

**The central opportunity or question.** The exploration kept returning to one question: *what would it mean for software understanding itself to become a durable, auditable, time-aware artifact — rather than a transient property of whatever tool last looked at the code?* Strata's architecture is unusually well-shaped to answer it, but the question also exposes the project's biggest strategic tension: breadth of ambition versus the unglamorous contract-hardening work (identity, schema versioning, provenance completeness) that every far-future direction depends on.

## 2. Project understanding

### What was inspected

- `README.md`, `AGENTS.md`, `docs/project-status.md`, `docs/risks-and-unknowns.md`, `docs/glossary.md`
- `docs/architecture/overview.md`, `docs/architecture/representations.md` (partial)
- `docs/planning/master-plan.md`, `docs/planning/long-term-vision.md` (full), `docs/planning/mid-term-phase-3-4.md` (partial)
- `docs/research/README.md` (index of 14 research notes), `docs/reports/pre-implementation-brainstorm.md` (partial)
- Repository structure: `core/`, `frontends/`, `cli/`, `plugins/`, `tests/fixtures/` (file listing and module names only; no code executed)

### What the project appears to be and how it currently works

**Observed (directly supported by inspected material):**

- A Cargo workspace with three crates: `strata-core` (scanner, build-model parsers for Makefile/Cargo/CMake/Meson/package.json/CMakePresets/compile_commands.json, fact store, graph, dataflow, diff, concepts, variants, config, plugins, cache, diagnostics, versions, deps, entity keys), `strata-frontends` (Rust, Python, Go, C, JavaScript, TypeScript frontends producing semantic models, CFGs, call graphs, preprocessor/build-constraint variant tagging), and `strata-cli` (scan, symbols, build/cmake/cargo/meson/package commands, dataflow, calls, concepts/query, diff, versions, facts, reach, search, entities, plugin list/run).
- A SQLite fact store with provenance fields (certainty/revision/source-kind/producer-version/derivation), `FACT_SCHEMA_VERSION`, schema migrations via `PRAGMA user_version`, FTS5 search, recursive-CTE reachability, export/import, content-addressed caches salted with format+crate versions.
- A plugin runtime (protocol v1, JSON over stdio, `plugin.toml` manifests, timeout + capability enforcement) with two example plugins; explicitly *trusted-local*, not a security boundary.
- `strata.toml` per-project configuration including `[scan]`, `[analysis] enabled`, `[concepts] paths`.
- `docs/planning/long-term-vision.md` already enumerates thirteen long-term workstreams (LT1–LT13) covering compiler-backed producers, effect/workflow/boundary/ecosystem representations, declarative rules, deeper reasoning, longitudinal intelligence, runtime evidence, agent-facing interfaces, formal methods, interoperability (SCIP/Glean/Kythe), trust tiers, and storage at scale.

**Documented (stated by docs, consistent with code layout but not independently verified line-by-line):**

- Phase 1 vertical slice complete; Phase 2 in progress with many listed increments (per `project-status.md`).
- The full architecture (logical services, representations, analysis engines) is *proposed*; only parts are implemented.
- Evidence-first is a recorded decision (`docs/decisions/evidence-first.md`).

**Inferred:**

- The project is effectively a one-to-few-person research-grade codebase moving fast via agent sessions (many `agent-session-*`/`handoff-*` reports dated 2026-12-06 through 2026-12-08).
- The documentation discipline (decision records, status labels, evidence basis sections) is unusually strong for a project this young, and the long-term vision doc is already ambitious — this report's job was to push *past* LT1–LT13, not repeat them.

**Unknown:**

- Target users/audience: no user research, no stated primary persona; "minimum useful product" is listed as an open question in `master-plan.md`.
- Performance characteristics at real-project scale (corpus benchmarks are a Phase 4 goal, not yet done).
- Whether any external consumers exist.
- Long-term funding/sustainability model.

### Assumptions that could materially affect the exploration

- The project intends to remain open-source (Apache-2.0, CONTRIBUTING.md exist) — assumed but not confirmed as a strategic commitment.
- "Evidence-first" will remain a non-negotiable constraint in any future direction; several dreamed ideas depend on it staying true.
- The Rust core and CLI-first posture will persist near-term; far-future directions assume the structured query layer (planned M1) eventually exists.

## 3. Inspiration research

Optional research was performed; it enriched the exploration mainly in four areas. All searches used general concepts only — no project details were sent anywhere.

### 3.1 Software archaeology and history-as-evidence

- **Herráiz et al., "An Empirical Approach to Software Archaeology"** (herraiz.org PDF) — defines "software archaeology" as recovering knowledge from code-plus-history; introduces indexes characterizing system age and maintenance. *Supports:* treating history not as a diff log but as an evidence source.
- **"Software History Under the Lens"** (Oregon State, ir.library.oregonstate.edu) — interview/survey study of 231 developers; proposes "3-LENS HISTORY"; key finding: developers examine history to recover *rationale* ("why is this this way?"), not just what changed. *Connection:* Strata's provenance/derivation chains are a machine-readable version of rationale-recovery — a capability developers currently do manually and painfully.
- **Immersive Software Archaeology (ISA)** (USI/ACM) — VR exploration of recovered architecture for unfamiliar legacy systems. *Connection:* suggests architecture-recovery-as-experience is a recognized problem; Strata's concept model is the data layer such experiences lack.
- **Landman, "Reverse Engineering Source Code" PhD thesis** (CWI) — empirical evidence that domain knowledge is recoverable from "modern legacy" code with good precision/recall. *Connection:* supports the feasibility of "as-built specification" generation.

### 3.2 Temporal knowledge and preservation

- **Bitemporal knowledge graphs** — BiTemporal RDF model (doi.org/10.3390/math13132109) and probabilistic bitemporal KGs for NELL/YAGO/Wikidata (LIPIcs TIME 2019; ACM 2018) distinguish *valid time* (when true in the world) from *transaction time* (when recorded). *Connection:* validates LT6/LT13's planned temporal model — Strata would be an early domain-specific instance of a known pattern.
- **Digital preservation strategies** — Smithsonian Archives and DPC Handbook describe three strategies: bit-level preservation, migration, emulation; format/hardware obsolescence is the core threat. *Connection:* reframes Strata's possible role — preserve the *interpretation* of software, not just the bits. This seeded the "digital paleontology" direction.

### 3.3 Software as ecosystem / living system

- **"The Evolutionary Ecology of Software"** (arXiv 2512.02953) and Royal Society B "Evolving complexity" — software dependency networks are scale-free; duplication–rewiring "tinkering" shapes architecture more than top-down design. *Connection:* legitimizes ecology metaphors (senescence, immune response, succession) as more than decoration.
- **CHAOSS metrics, PRIME longitudinal metrics, OSS-CARE** — community health measured via longitudinal process metrics (contributor density, retention, issue spoilage) rather than snapshots/stars. *Connection:* precedent for "vital signs" products; also a warning — snapshot metrics mislead, longitudinal ones inform.
- **Software product lines / feature models / UVL** (JSS 2024, Springer FM book) — variability modeling is a 30-year field with standardized languages (UVL) and SAT-based reasoning. *Connection:* Strata's variant dimension is a code-facts-level instance of a mature discipline; the "multiverse" direction can borrow feature-model reasoning.

### 3.4 Agents, provenance, and audit economies

- **Agent codebase-index research** — "Code Isn't Memory" (arXiv 2606.22417) and CodeNib (arXiv 2607.25431) show structural indexes measurably improve coding-agent resolve/localization; Sourcegraph's context-engine post describes retrieval+ranking under token budgets. *Connection:* the "agent memory" direction is a live, evidenced need — but existing work optimizes *retrieval*, not *epistemic state* (what is known vs. assumed vs. contradicted).
- **SLSA/in-toto provenance** (slsa.dev spec v1.2) — build provenance as attestation with builder identity, materials, reproducibility claims. *Connection:* "build autobiography" direction — Strata's build models could eventually emit or consume equivalent semantic provenance.
- **Technical due diligence / source-code audit market** — multiple vendors (Proven Diligence, FOSSID, Sphere, Safyron) sell manual code audits for M&A; "blind scans," key-person risk, and *build reproducibility* are standard checklist items. *Connection:* a real economic context where evidence-grade software understanding is already purchased expensively and manually.

## 4. Dreaming overview

### Lenses used

Two rounds of idea generation under deliberately varied lenses:

1. **Capability/scale** — what if Strata became vastly more capable, ambient, or autonomous?
2. **Audience inversion** — historians, archivists, auditors, educators, future maintainers, agents, ecosystems — not just developers.
3. **Relationship change** — what if Strata changed how people relate to a codebase, a build, a team, or a body of knowledge?
4. **Category escape** — infrastructure, medium, collaborator, immune system, museum, time machine — things that don't fit "tool."
5. **Horizon stretching** — next increment, ~3–5 years, far-future.
6. **Assumption reversal** — what if Strata generated code/docs/specs instead of analyzing them? What if unknowns were the product? What if the unit of analysis were a *configuration* or a *point in time* rather than a file?
7. **Cross-domain grafting** — ecology, paleontology, epidemiology, cartography, immunology, archaeology, economics of attention.
8. **Combination** — pairing unrelated concepts (evidence × time; variants × epigenetics; provenance × supply chain; unknowns × navigation).

### Range of possibilities generated

Roughly thirty distinct ideas (full ledger in §10), spanning:

- **Grounded extensions:** agent semantic memory, unknowns cartography, configuration multiverse, semantic referee, vital-signs metrics, reverse-requirements generation, federated ecosystem commons, build autobiography, boundary forensics.
- **Ambitious but plausible:** digital paleontology, the question compiler, semantic passports, living documentation with self-audit.
- **Speculative/far-future:** software phylogenetics across projects, semantic weather forecasting, museum-grade curated exhibits, negotiation protocols between competing models of one codebase.

### How current constraints were set aside

During generation, implementation cost, team size, performance, market timing, and even Strata's own "no universal IR" and "static-first" commitments were bracketed. Ideas were allowed to violate current architecture (e.g., runtime-coupled twins, generative outputs) provided their *seed intuition* was recorded. Constraint-checking happened only in Phases 4–6.

## 5. Developed possibilities

Six directions were selected for deeper development — a mix of grounded, ambitious, speculative, and assumption-challenging. Each is labeled with its degree of speculation.

### D1 — The Evidence Broker for Agents (agent-facing semantic memory)

**Concept.** Strata becomes the persistent, queryable *epistemic state* of a codebase for coding agents: not just "what does this code do" (retrieval — already crowded) but "what is established, what is inferred, what was contradicted, under which configuration, as of which revision, with what evidence." Agents inherit prior verified findings, explicit unknowns, and unresolved disagreements instead of re-deriving or confidently guessing.

**Connection to project.** Directly extends LT9 (agent-facing interfaces) and the agent-facing-semantic-interfaces research note. The differentiator vs. existing codebase indexes (arXiv 2606.22417, CodeNib 2607.25431, Sourcegraph) is epistemic state: provenance, certainty labels, variant scope, temporal validity, and *known unknowns* — all already first-class in Strata's fact envelope.

**What would need to be true.** Structured query contracts (planned M1); an agent-context budget model; a decision on how agents should treat "unknown" results (the research suggests agents benefit from knowing what *not* to trust); privacy model for any hosted mode.

**Benefits/risks.** Benefit: measurably better agent grounding and auditability; agents could cite Strata facts. Risks: agents may over-trust labeled facts; prompt-injection via source-derived content; the "memory" could ossify stale beliefs unless temporal invalidation is rigorous.

**Stages.** (a) `explain_entity`/`coverage_report` structured payloads; (b) agent tools over the query layer; (c) cross-session memory with snapshot pinning; (d) optional MCP transport.

**Experiment.** Hand-compare: give an agent (i) raw repo access vs. (ii) repo + Strata evidence bundle on a bounded task; measure correctness, token cost, and hallucinated-confidence. The CodeNib/"Code Isn't Memory" papers provide methodology precedent.

**Advance/revise/stop signals.** Advance if evidence bundles reduce agent errors or cost on real tasks; revise if agents ignore provenance and only use summaries; stop if the maintenance cost of keeping evidence fresh exceeds value.

**Speculation:** near-term plausible (LT9 path), far-future ambitious.

### D2 — The Map of Ignorance (productizing unknowns)

**Concept.** Almost every code tool reports what it found; almost none systematically reports what it *failed* to understand. Strata already has the primitives — structured diagnostics, `unknown`/`not-analyzed` certainty categories, per-variant coverage, "analysis failed" states. The direction: make ignorance a navigable, queryable, first-class artifact — a cartographic layer over the semantic fabric showing coverage terrain, uncertainty gradients, and the seams where every representation breaks down.

**Connection to project.** This is the radical reading of "unknown is a result" (`master-plan.md` principle 4). It requires no new analysis engines — it requires *aggregation and presentation* of existing gap signals, which makes it unusually cheap relative to its distinctiveness.

**What would need to be true.** A coverage/unknowns fact family (partially exists via diagnostics); a query surface that can aggregate gaps by region/language/variant; honest UI that cannot render "0 issues" when the truth is "0 analyzed."

**Benefits/risks.** Benefits: onboarding ("where is this system least understood?"), risk review (unknown regions ≈ un-audited regions), research instrument (frontier maps of software understanding). Risks: users may read coverage maps as quality scores; incomplete frontends could produce misleadingly sparse maps unless coverage is itself modeled.

**Stages.** (a) `strata coverage` report over a corpus pilot; (b) unknowns-as-facts with region/variant dimensions; (c) longitudinal coverage drift; (d) "frontier" aggregates (anonymized, opt-in).

**Experiment.** Run a coverage report on one real corpus project; ask maintainers whether the unknown-map matches their intuition of where the system is least understood.

**Advance/revise/stop.** Advance if maintainers confirm the map is informative; revise if unknowns cluster trivially (e.g., all in generated code — still useful, but different product); stop if coverage cannot be made honest.

**Speculation:** grounded near-term; the far-future "public frontier map" is speculative.

### D3 — The Multiverse of Configurations

**Concept.** Strata's variant model treats configuration as a dimension rather than a copy of truth. Pushed further: the *configuration space itself* becomes the object of analysis. Which truths exist? Under which feature/platform/toolchain combinations does entity X exist, call Y, or behave differently? Configuration-space exploration — with feature-model-style reasoning (the software-product-line literature, UVL/FeatureIDE) borrowed as inspiration — turns "the project has several truths" into an interactive, queryable multiverse.

**Connection to project.** Variants are already implemented and tagged across frontends; constraint-satisfaction queries exist (`core::variant`). The far-future version adds *reasoning over the variant lattice*: satisfiability of configuration combinations, coverage of variant space by analyses, and "variant differential" reports (what changes between debug/release, OS A/B, feature on/off).

**What would need to be true.** A canonical variant vocabulary (platform, toolchain, feature, environment, generated-code, user dimensions — partially listed in LT contracts); bounded constraint solving; corpus evidence that variant-space questions are actually asked.

**Benefits/risks.** Benefits: config-dependent bugs become first-class; "did we test this under the variant where it matters?" becomes answerable; product-line engineering gains a semantic evidence layer. Risks: combinatorial explosion; most users may only care about 2–3 variants; feature models are a mature field with existing tools — Strata must add *evidence*, not re-implement configurators.

**Stages.** (a) variant-differential reports over existing variant facts; (b) variant-space coverage metrics; (c) bounded satisfiability queries; (d) integration with external feature models as imported evidence.

**Experiment.** Take a real multi-config project (e.g., a crate with `#[cfg]` features); enumerate the variant space Strata observes vs. the space the build system allows; measure the gap.

**Speculation:** grounded-to-ambitious; the "multiverse browser" UX is speculative.

### D4 — Digital Paleontology (semantic capsules)

**Concept.** Digital preservation theory distinguishes three strategies: bit-level preservation (git already does this), migration (modern tooling re-reads old formats), and emulation (running original software). Strata suggests a fourth, orthogonal strategy: **interpretation preservation** — a content-addressed "semantic capsule" containing the fact store, frontend/parser versions, concept definitions, variant model, and provenance at a point in time, so that a dead or legacy system's *understanding* can be re-constituted and re-interrogated even after the original toolchain is gone.

**Connection to project.** The fact store is already versioned and exportable; caches are content-addressed and version-salted; provenance records producer versions. The missing pieces: pinning the *interpretive stack* (frontend versions, concept definitions, analysis definitions) as a first-class capsule artifact, and defining capsule portability/migration semantics.

**What would need to be true.** Export/import stability guarantees; a capsule format with explicit schema versions; honesty about what a capsule can and cannot preserve (it preserves *conclusions with evidence*, not the ability to re-derive them without the original sources).

**Benefits/risks.** Benefits: software archaeology becomes reproducible; institutional memory survives staff turnover and toolchain death; due-diligence and preservation contexts gain a new artifact type. Risks: capsule formats themselves obsolesce; storage growth across revisions; temptation to treat capsules as ground truth when they are versioned interpretations.

**Stages.** (a) `strata capsule export` on a fixture (fact store + versions + definitions); (b) capsule import on a different Strata version with explicit migration diagnostics; (c) capsule-of-capsule federation; (d) archive-partner pilots.

**Experiment.** Round-trip a capsule across two Strata versions on the vertical-slice fixture; document exactly which conclusions survive, which degrade, and which become explicitly unknown.

**Speculation:** ambitious but plausible; "museum" applications are speculative.

### D5 — The Semantic Referee (equivalence evidence for change)

**Concept.** For large migrations, framework upgrades, and AI-assisted refactors, the expensive question is not "does it compile" but "what behavior changed, where, and with what evidence?" Strata's semantic diff, variants, provenance, and data-flow facts could power an *evidence-backed equivalence claim*: bounded statements like "these 40 functions are semantics-preserving renames (evidence: call-graph isomorphism + dataflow equivalence over documented subset), these 3 are known deviations (evidence: ...), and this region is unknown (reason: ...)."

**Connection to project.** `core::diff` already compares semantic snapshots; metamorphic and differential testing are named in the glossary; LT4 plans bounded symbolic/abstract reasoning. The referee direction is about *packaging* equivalence evidence for consequential changes — connecting to the automated-refactoring research note's recommendation that Strata plan/evidence while specialized tools edit.

**What would need to be true.** Stable entity identity across revisions (LT6 prerequisite); equivalence-relevant analysis coverage per language; a claim vocabulary distinguishing "proven within subset," "inferred," and "unknown."

**Benefits/risks.** Benefits: makes AI-assisted mass change auditable; supports regulated-industry migration; turns "trust me" into "inspect the evidence." Risks: equivalence claims are only as strong as coverage — the referee must be loud about its blind spots or it becomes a false-assurance machine; adversarial misuse (using weak evidence to rubber-stamp bad changes).

**Stages.** (a) semantic-diff evidence reports on fixture migrations; (b) per-language equivalence coverage matrix; (c) claim-typed diff payloads (`strata-entities`-style versioned schema); (d) integration hooks for codemod tools.

**Experiment.** Take a real rename/refactor commit series; have Strata produce an evidence report; have a human reviewer check whether the report's confidence labels match their own judgment.

**Speculation:** grounded near-term for narrow claims; full behavioral equivalence is far-future and must stay hedged.

### D6 — Vital Signs (software senescence and "bus factor of understanding")

**Concept.** Ecology-inspired, longitudinal health metrics for codebases — but computed over Strata's *semantic* facts rather than just commit/issue activity: architecture drift, knowledge concentration (how many entities are explainable by how few concept definitions), churn-versus-understanding ratio, "dark regions" growth, boundary instability. The distinctive metric candidate: **bus factor of understanding** — the minimum number of people (or agent sessions) whose accumulated evidence coverage would be lost if they left.

**Connection to project.** CHAOSS/PRIME/OSS-CARE research shows longitudinal process metrics beat snapshots; Strata adds the semantic layer those tools lack. LT8's ecosystem models and LT6's longitudinal intelligence are prerequisites.

**What would need to be true.** Longitudinal fact storage (LT13); concept-coverage metrics; honest treatment of "unmeasured ≠ healthy" — metrics must carry their own coverage.

**Benefits/risks.** Benefits: due-diligence, team planning, acquisition review (key-person risk is already a checklist item in the M&A literature); research value. Risks: metrics get gamed or over-trusted; Goodhart's law; privacy if contributor-level data is involved.

**Stages.** (a) single-project senescence report from existing facts; (b) corpus-level aggregates; (c) opt-in benchmarks.

**Experiment.** Compute candidate vital signs on two corpus projects with known histories; check whether trends match maintainer anecdote.

**Speculation:** grounded metrics, speculative product.

## 6. Idea evolution

Notable mutations, combinations, and dispositions (full ledger in §10):

- **"Agent-facing interfaces" (LT9) mutated into D1.** The planning docs frame agent interfaces as *queries*; dreaming pushed it to *memory* — persistent epistemic state across sessions. The useful seed: agents need not just answers but *the shape of what's unknown*. The LT9 framing was preserved as the near-term stage of D1.
- **"Unknown is a result" (a master-plan principle) mutated into D2.** Originally a correctness discipline (don't silently omit), it became a potential *product category*. The mutation kept the honesty constraint: coverage maps must model their own blind spots.
- **"Configuration variants" mutated into D3.** Variants were a storage/tagging concern; the mutation makes the *space* of configurations the analyzed object, borrowing feature-model reasoning from the software-product-line literature found in research.
- **"Historical model" (representation) + digital-preservation research combined into D4.** Neither alone suggested "interpretation preservation"; the preservation literature's bit-level/migration/emulation trichotomy revealed the missing fourth strategy.
- **"Semantic diff" + metamorphic/differential testing + the refactoring research note combined into D5.** The pieces existed separately; the combination — *evidence-typed equivalence claims* — is new.
- **"Ecosystem health" research + Strata's fact model combined into D6.** External metrics literature supplied the longitudinal methodology; Strata supplies the semantic substrate.
- **Set aside (seeds preserved):**
  - *Software phylogenetics* — copy-paste lineage across projects. Seed kept: provenance-aware similarity could eventually power "lineage-aware" external models; parked because it needs LT8 external models plus a privacy/legal framework first.
  - *Semantic weather forecasting* — probabilistic defect/decay prediction. Parked: statistical ranking is explicitly the *last* engine in LT4's ordering; premature.
  - *Museum of Software* — curated exhibits. Parked: lovely but depends on D4 capsules plus an audience that doesn't exist yet; kept as a framing device for capsule demos.
  - *Negotiated reality* — competing models of one codebase. Evolved: its useful core (frontend disagreement as first-class data) folded into D1's "inherited disagreements" and D5's evidence conflicts.
  - *Question compiler* — NL → bounded analysis plan. Folded into D1 as the eventual agent-tool surface.
- **Return to earlier phases:** inspiration research on preservation (Phase 2) caused a return to Phase 3, generating D4 and the museum idea; agent-index research caused D1's mutation from "interface" to "memory."

## 7. Research and evidence

### What the research established

- **Software archaeology is a recognized field** with empirical studies showing developers use history primarily to recover *rationale*, and that domain knowledge is recoverable from modern legacy code (Herráiz; Oregon State 3-LENS study; Landman thesis). *Supports D4, D5, D2.*
- **Bitemporal knowledge graphs are an established pattern** (BiTemporal RDF; probabilistic bitemporal KGs over NELL/YAGO/Wikidata) with exactly the valid-time/transaction-time split LT6/LT13 already plan. *Supports the temporal direction; Strata would be a domain instance.*
- **Digital preservation has a known strategy trichotomy** (bit-level, migration, emulation) with obsolescence as the core threat. *Revealed the "interpretation preservation" gap → D4.*
- **Agent codebase indexing measurably improves agent performance** (two 2026 arXiv papers with controlled evaluations; Sourcegraph production post). *Supports D1's premise; also shows the retrieval layer is crowded — the differentiator must be epistemic, not indexical.*
- **Longitudinal ecosystem metrics outperform snapshots** (CHAOSS, PRIME, OSS-CARE, contributor-density study). *Supports D6's methodology; warns that snapshot metrics mislead.*
- **Software product lines offer 30 years of variability modeling** (feature models, UVL standardization, SAT reasoning). *Supports D3's feasibility while warning against re-implementing configurators.*
- **Build provenance attestation is a live standard** (SLSA v1.2/in-toto). *Supports the "build autobiography" seed; Strata could emit semantic-layer provenance adjacent to, not competing with, SLSA.*
- **A real market buys manual code understanding** (technical due diligence, source-code audits for M&A; "blind scan" practice; key-person and build-reproducibility checklist items). *Supports the economic plausibility of D2/D5/D6 outputs.*

### What it did not establish

- Whether agents will actually *use* provenance/uncertainty labels or just extract summaries (D1's key assumption — untested).
- Whether "unknowns maps" are informative to maintainers or just noise (D2 — needs the proposed experiment).
- Whether configuration-space questions matter to Strata's actual future users (D3 — no user research exists).
- Preservation-capsule demand (D4 — plausible analogy, no evidence of demand).
- Equivalence-claim acceptance by reviewers/auditors (D5 — needs the human-check experiment).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations above; project docs for observed/documented facts.
- **Inference:** that Strata's fact envelope is differentiated vs. agent retrieval indexes; that unknowns aggregation is cheap relative to its distinctiveness; that preservation strategies map cleanly onto Strata artifacts.
- **Speculation:** every far-future framing (museum, frontier maps, senescence indices as product, agent memory across organizations); all horizon estimates.

## 8. Risks, tradeoffs, and open questions

### Technical

- **Contract debt is the real critical path.** Every developed direction depends on LT contracts (entity identity, provenance completeness, fact schema versioning, analysis-pass metadata) that are still stabilizing. Far-future dreaming does not relax this; it raises the stakes.
- **Combinatorial variant space** (D3) and **temporal storage growth** (D4, LT13) are known scaling risks already tracked in `risks-and-unknowns.md`.
- **Coverage honesty** (D2, D5, D6): any aggregation of gaps/metrics can mislead if it doesn't model its own coverage. This is a design constraint, not a nice-to-have.

### Social / ethical / privacy

- **Semantic fingerprints and capsules could leak.** A "portable project fingerprint" or shared capsule may reveal architecture, dependencies, or even source-derived content. Any federation/share feature needs a privacy model *before* implementation.
- **Agent memory cuts both ways.** Persistent epistemic state could entrench stale or wrong beliefs across sessions; temporal invalidation must be rigorous, and agents must be able to challenge inherited "facts."
- **Metrics Goodhart risk** (D6): vital signs will be gamed if they become targets.
- **False assurance** (D5): equivalence claims are only as strong as coverage; the referee must make blind spots louder than conclusions.
- **Preservation paradox** (D4): Strata itself may become obsolete; capsules must be designed for migration, not permanence.

### Legal / accessibility / environmental

- **License/IP:** code-derived semantic facts may raise questions about derivative-work status in some jurisdictions — worth a research note before any hosted/federated product.
- **Accessibility of outputs:** evidence-heavy reports can overwhelm; human-readable renditions remain necessary (consistent with "machine-readable first, human-readable second").
- **Environmental:** longitudinal corpus analysis at scale has real compute cost; incremental design mitigates but doesn't eliminate.

### Open questions the exploration surfaced

1. Who is Strata *for*? The docs deliberately leave "minimum useful product" open; every developed direction implies a different primary user (agent harness, maintainer, auditor, archivist, ecosystem).
2. Does "unknown" want to be a product, or only a discipline? (D2's fate hinges on this.)
3. Should Strata's far-future identity be *tool*, *memory*, *instrument*, or *commons*? The directions pull in different directions.
4. What is Strata's own obsolescence plan? (D4 turns this into a feature.)

## 9. Possible experiments and development paths

All are proposals only — nothing here is implemented or committed.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| E1 | `coverage`/`unknowns` report over one real corpus project; maintainer review | D2 | Low (aggregation over existing facts) | Whether unknown-maps are informative or noise |
| E2 | Agent A/B: repo-only vs. repo + Strata evidence bundle on bounded tasks | D1 | Medium (needs structured payloads first) | Whether epistemic context helps agents; methodology precedent exists |
| E3 | Capsule round-trip across two Strata versions on vertical-slice fixture | D4 | Low-medium | Which conclusions survive version drift; defines capsule semantics |
| E4 | Variant-space enumeration vs. build-system-allowed space on a cfg-heavy project | D3 | Low | Whether the observed/allowed gap is interesting |
| E5 | Semantic-diff evidence report on a real rename/refactor series; human confidence check | D5 | Low-medium | Whether confidence labels match reviewer judgment |
| E6 | Candidate vital-signs metrics on two corpus projects with known histories | D6 | Medium (needs history storage) | Whether semantic senescence signals precede known events |
| E7 | Interview/desk research: do maintainers, auditors, or archivists want any of these artifacts? | All | Low | The audience question the docs leave open |

**Dependencies to resolve before serious investment:** M1 structured query contracts; LT6 entity-identity stability; LT13 temporal storage decisions; a privacy model for anything shared; corpus baselines (Phase 4) for any metric claims.

## 10. Idea ledger

Compact record of important ideas, origins, evolution, and status. Statuses: new / evolving / combined / developed / set aside / discarded.

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Evidence Broker for Agents | Persistent epistemic state (known/inferred/unknown/contradicted) as agent memory | LT9 mutation + agent-index research | **Developed (D1)** |
| 2 | Map of Ignorance | Navigable cartography of what Strata cannot explain | "Unknown is a result" mutation | **Developed (D2)** |
| 3 | Multiverse of Configurations | Configuration space as analyzed object; variant-differential reasoning | Variant model + SPL/feature-model research | **Developed (D3)** |
| 4 | Digital Paleontology | Interpretation-preserving semantic capsules for dead/legacy systems | Preservation literature + history representation | **Developed (D4)** |
| 5 | Semantic Referee | Evidence-typed equivalence claims for migrations/refactors | Diff + metamorphic testing + refactoring research | **Developed (D5)** |
| 6 | Vital Signs | Semantic senescence metrics; bus factor of understanding | Ecology research + ecosystem-health literature | **Developed (D6)** |
| 7 | Software Phylogenetics | Copy-paste lineage, fork genealogy, reuse evolution across projects | Ecology/genomics analogy | Set aside — needs LT8 + legal/privacy framework |
| 8 | Semantic Weather | Probabilistic forecasts of defect/decay emergence | Statistical-ranking engine + ecology | Set aside — premature per LT4 ordering |
| 9 | Museum of Software | Curated, self-auditing exhibits of significant codebases | Free invention + archaeology research | Set aside — depends on D4 + audience |
| 10 | Negotiated Reality | Competing frontend/compiler models of one codebase; disagreement as data | Assumption reversal (consensus vs. conflict) | Combined → folded into D1/D5 |
| 11 | Semantic Passport | Minimal privacy-preserving project fingerprint for screening/matching | M&A/due-diligence inspiration + boundary model | Evolving — privacy model needed first |
| 12 | Question Compiler | NL question → bounded analysis plan → evidence-budgeted answer | Agent-interface extrapolation | Combined → D1 surface |
| 13 | Living Documentation | Docs generated from evidence that flag themselves stale on drift | Concepts model + "docs that can't lie" | Evolving — near-term feasible via concepts export |
| 14 | Build Autobiography | Semantic-layer provenance for builds, adjacent to SLSA/in-toto | Build model + SLSA research | Evolving — needs LT2 build-project maturity |
| 15 | Boundary Forensics | Mapping dark matter: generated code, schemas, FFI, vendored blobs | LT5 boundary model + "dark matter" framing | Evolving — overlaps D2 unknowns |
| 16 | Last-Maintainer Problem | Institutional memory outliving people; onboarding as query | Software archaeology + agent memory | Combined → D1/D4 |
| 17 | Epistemic Time Machine | "What did we believe on date X, and why" — replay of conclusions | Bitemporal KG research + LT6 | Evolving — LT6 prerequisite |
| 18 | Semantic Checksum | Content-addressed behavior fingerprints for equivalence | D5 mutation | Combined → D5 |
| 19 | Auditable Artifacts | Reports whose every claim links to queryable evidence | Evidence-first principle pushed to outputs | Evolving — cheap, valuable everywhere |
| 20 | Frontier Map | Anonymized aggregate of what the world's code is/isn't understood | D2 at civilizational scale | Speculative — privacy + governance unsolved |
| 21 | Antibody Library | Community-maintained recognition of known-bad/vulnerable patterns | LT8 ecosystem models + security framing | Evolving — trust-tier design needed |
| 22 | Analysis App Store | Versioned, tested, provenance-emitting third-party analyses | Plugin runtime extrapolation | Evolving — LT12 trust tiers prerequisite |
| 23 | Codebase Organism | Metabolism/homeostasis/senescence metaphors guiding metric design | Ecology research | Combined → D6 (as metric inspiration, not literal claim) |
| 24 | Strata Societies | Federated instances exchanging provenance-safe aggregates | Federation extrapolation of LT8 | Speculative — governance unresolved |
| 25 | Semantic Seed | Portable minimal fingerprint enabling matching without source sharing | Passport mutation | Set aside — subsumed by passport's privacy questions |
| 26 | Digital Twin of Understanding | Living simulation distinguishing observed/inferred/runtime | LT7 runtime evidence + boundary model | Speculative — LT7 deferred for good reasons |
| 27 | Reverse Requirements | As-built specification recovery with evidence links | Landman thesis + concepts | Evolving — overlaps D5/D6 |
| 28 | Immune System | Anomaly detection as "inflammation" around churn hotspots | Ecology metaphor | Evolving — overlaps D6/D8 |
| 29 | Stratigraphy of Refactors | Audit layers for AI-assisted mass changes | Paleontology + D5 | Combined → D5 |
| 30 | Docent | Exhibit guide answering questions using only cited evidence | Museum + question compiler | Set aside — charming demo of D1+D4 |

## 11. Closing synthesis

### What the exploration suggests about deeper potential

Strata's documented ambition (LT1–LT13) is already a coherent platform vision. What dreaming added is a candidate **identity**: Strata is best understood not as "a better code analyzer" but as **infrastructure for durable, auditable software understanding** — a system whose outputs are claims-with-evidence that remain inspectable across time, configuration, toolchain, and consumer (human, agent, auditor, archivist). Every developed direction is a different *surface* over that same substrate:

- D1 sells it to agents (memory)
- D2 sells it as cartography (ignorance)
- D3 sells it as reasoning (multiverse)
- D4 sells it as preservation (deep time)
- D5 sells it as assurance (equivalence)
- D6 sells it as telemetry (vital signs)

The unifying tension: **the substrate is the moat, and the substrate is also the bottleneck.** Evidence-first provenance is what no competitor has — but it only pays off if the contracts carrying it (identity, schema, temporal metadata, coverage honesty) are finished. The far-future directions are not a reason to skip Phase 2/3 hardening; they are the reason the hardening matters.

### Most fruitful tensions and questions to keep in view

1. **Tool vs. memory vs. instrument vs. commons** — the audience question remains genuinely open and is the highest-leverage decision the exploration surfaced.
2. **Honesty as feature vs. honesty as cost** — "unknown is a result" is Strata's signature and its potential product; whether users reward or punish visible ignorance is untested.
3. **Depth vs. breadth, revisited** — every far-future direction rewards *semantic depth in fewer places* over *coverage of more places*; the corpus-pilot discipline in the docs is the right hedge.
4. **Strata's own mortality** — D4 suggests the project's most romantic future is ensuring its interpretations outlive its toolchain. Worth holding as a design value even if never productized.
5. **The agent question is now, not later** — the research shows agent-context is a live, evidenced need; D1's near-term stage is probably the most actionable developed direction, but only after M1 query contracts exist.

### Handoff notes

- **What was done:** full exploration per the dreaming protocol; one report created at `docs/reports/project-dreaming-far-future-2026-12-09.md`. No code, tests, or project files outside `docs/` were touched; no commands were executed beyond read-only inspection; web research used only general concepts.
- **What was inspected:** listed in §2. No source files were read line-by-line; capability claims rely on `project-status.md` and module/file listings.
- **What remains:** all developed directions are proposals. The cheapest next probes are E1 (coverage report), E3 (capsule round-trip), and E7 (audience research). None should start before the M1/LT contract gates noted in §9.
- **Where to look:** `docs/planning/long-term-vision.md` (LT1–LT13 already cover much of the substrate work); `docs/planning/master-plan.md` (open questions this report amplifies); `docs/research/` (agent-facing interfaces, temporal KGs, preservation-adjacent notes).
- **Uncertainty:** audience/user needs are entirely unestablished; all market claims are inference from vendor presence and research activity, not demand evidence; performance at scale is unmeasured.

---

*This report is an exploration artifact. Its ideas are not commitments, its horizons are not schedules, and its "developed" labels indicate depth of reasoning, not readiness to build.*

**Last updated:** 2026-12-09
