# Project Dreaming, Run 2: Strata as Deep Time, Memory, and Organism

**Date:** 2026-12-09
**Type:** Exploratory report (second run; not a roadmap, decision record, or commitment)
**Scope:** Fresh possibility-space exploration of Strata, deliberately using lenses disjoint from [run 1](project-dreaming-far-future-2026-12-09.md)
**Relationship to run 1:** Run 1 explored Strata as epistemic infrastructure (agent memory, unknowns cartography, configuration multiverse, preservation capsules, semantic referee, vital signs). Run 2 asks different questions: What if Strata were a *memory technique*, an *ecosystem*, an *organism*, a *geological record*, or an *end-of-life planner*? Where run 1 asked "what can Strata tell us," run 2 asks "what kind of thing is Strata?"

## 1. Executive summary

**The project's apparent core.** Unchanged from run 1: Strata is a software-understanding platform built on typed, provenance-carrying facts, multiple representations, configuration variants, and explicit unknowns — implemented as a Rust workspace with six language frontends, five-plus build-system parsers, a SQLite fact store, analyses, concepts, and a v1 plugin runtime. Since run 1 (same day), the repository merged ~15 PRs deepening Makefile/CMake/Meson/package.json modeling and adding an analysis-pass contract registry (`core::passes`, `strata passes`) — evidence that contract-hardening, the critical path identified in run 1, is actively progressing.

**The most important possibilities discovered.** Run 2's dominant discovery is that Strata's fact store is already, structurally, several well-studied systems wearing one costume:

- A **stigmergic environment** — analyses could leave decaying traces that coordinate subsequent work, the same mechanism by which ants and open-source communities self-organize.
- A **MAPE-K control loop** — IBM's autonomic-computing reference architecture (Monitor-Analyze-Plan-Execute over Knowledge) describes almost exactly what Strata's producers/analyses/fact-store/scheduler already are; the far-future move is closing the loop so the system monitors and re-plans its own understanding.
- A **design-rationale substrate** — 40 years of QOC/IBIS/DRL tools tried to capture *why* decisions were made and failed mainly because rationale lived apart from code; Strata's entity-bound facts with provenance are the missing substrate.
- An **epidemiological contact network** — change/defect propagation is already modeled with SIR epidemic models in the literature, and a 2026 paper models fault spread among concurrent agent-authored pull requests; Strata's graphs are exactly the contact network such models need.
- A **calibration instrument** — the literature shows static-analysis tools disagree widely and report low precision, yet nobody measures whether *stated confidence* corresponds to observed correctness; Strata's certainty labels make it one of the few tools positioned to audit its own honesty.

**The central opportunity or question.** Run 1 surfaced "what would it mean for understanding to become a durable artifact?" Run 2 surfaces a sharper version: *Strata may be the first system whose fact store can serve as the shared environment for a self-coordinating ecology of analyses — and the first tool able to measure whether its own confidence labels deserve trust.* The question becomes: does Strata want to be a *library* of understanding, or a *weather system* of it?

## 2. Project understanding

### What was inspected

- Everything from run 1 (README, AGENTS.md, project-status, risks, glossary, architecture overview + representations, master plan, long-term vision, mid-term plan, research index, prior brainstorm report, repo structure).
- **New since run 1:** `git log`/`git status`/`git diff` showing ~15 merged PRs in the interim: Makefile `include`/conditionals/pattern-rules/order-only/`$(wildcard)`/target-specific variables; CMake `--platform` presets and generator-expression evaluation; Meson `run_command()`/`generators()`/`meson.options`/`foreach` binding; package.json dependency `spec_kind` classification, `exports`/`imports` conditional resolution with semver-range evaluation, `--run` script sequences; `compile_commands.json` parsing; `core::passes` analysis-pass contract registry exposed via `strata passes [--json]`.
- This run's report file (new).

### Updated project model

All run-1 observations stand. Updates:

- **Observed:** The analysis-pass contract (`AnalysisPass` metadata: inputs, produced fact types, entity scope, precision profile, assumptions, resource budget, cache-key inputs, invalidation deps, determinism, limitations; `PASSES` registry over all dataflow/callgraph/entities/concepts/diff/versions/deps passes) now exists — a Phase 2 milestone run 1 listed as pending. No scheduler yet.
- **Observed:** Build-model parsing is deepening fast — Makefile subset now covers includes, conditionals, pattern rules, wildcards, order-only prereqs, target-specific vars; CMake evaluates platform presets and decidable generator expressions; package.json resolves export maps and semver-ish conditions.
- **Documented (unchanged):** LT1–LT13 long-term workstreams; evidence-first decision; "unknown is a result" principle.
- **Inferred:** The project's bottleneck remains what run 1 identified — contracts before breadth — but the pace suggests agent-driven development can absorb contract work quickly once prioritized.

### Assumptions carried forward

Same as run 1 (open-source intent, evidence-first as non-negotiable, Rust core + CLI-first near-term). New assumption for this run: the fact store's existing fields (certainty, producer, revision, derivation, `created_at` indexes) are sufficient substrate for the ecology/calibration directions — plausible but unverified at scale.

## 3. Inspiration research

Four searches in domains disjoint from run 1 (which covered archaeology, preservation, bitemporal KGs, ecology metrics, agent indexing, SLSA, SPLs, due diligence). All used general concepts only.

### 3.1 Endangered programming languages and linguistic preservation

- **Software Heritage** (softwareheritage.org/swhap) — archives 26B+ source files from 400M+ repos, but states legacy code "requires a completely different strategy": format variety, physical media, *living authors whose knowledge is essential context*, supporting materials. *Connection:* bits are the easy part of preservation; living interpretation is the hard part — exactly Strata's layer.
- **COBOL/legacy preservation communities** (github.com/sorenroug/COBOL-preservation; ICL 1900 preservation pages; University of Minnesota COBOL archives with oral histories) — preservation efforts center on *running* old compilers and capturing *oral history*, not just storing files. *Connection:* for dying languages, the semantic model, frontends, and concept definitions are the "compiler" that must be preserved alongside the code — strengthens run-1 D4 with a linguistic-preservation framing.

### 3.2 The method of loci (art of memory)

- **Frances Yates, "The Art of Memory"** (Warburg Institute PDF) and **Stanford Encyclopedia of Philosophy** (plato.stanford.edu, Ancient Imagery Mnemonics) — the oldest formal mnemonic: ordered *places* + striking *images*; attributed to Simonides; argued to have shaped the Western intellectual tradition. Quintilian's description: visualize a building, place images on loci, visit them in order to retrieve. *Connection:* memory techniques succeed by binding *spatial structure* to *vivid content*. Strata's semantic fabric has content (entities/facts) but no designed "places" — a possible direction: generate navigable spatial/structural mnemonics from the fact graph for human and agent memory.

### 3.3 Stigmergy

- **Theraulaz & Bonabeau, "Stigmergy as a Universal Coordination Mechanism"** (Springer PDF); **Heylighen's formulation** — work leaves traces in the environment that stimulate subsequent work; pheromone decay encodes *recency/relevance* (depleted trails fade, fresh trails strengthen). *Connection:* Strata's fact store could become the environment in which analyses coordinate: derived facts as pheromone traces, decay = staleness, reinforcement = re-validation. The scheduler becomes unnecessary central planning — order emerges from traces.
- **Bolici/Howison/Crowston, "Stigmergy and Implicit Coordination in Software Development"** (crowston.syr.edu PDF) and NSF peer-production paper — stigmergy observed in open-source coordination: "the shared material itself can be a coordination mechanism." *Connection:* empirical precedent that software work already self-organizes via artifacts; Strata would make those traces *semantic* rather than incidental.

### 3.4 Digital legacy and end-of-life data

- **"Digital Legacy: A Systematic Literature Review"** (ACM TOCHI, dl.acm.org/doi/10.1145/3610059) — proposes lifecycle: *encoding → accessing → dispossessing*; multi-generational networks matter.
- **CHI 2026 paper on postmortem account access** (dl.acm.org/doi/10.1145/3772318.3791633) and **"environmental scan of online platforms"** (par.nsf.gov/servlets/purl/10623815) — platforms provide sanctioned end-of-life support in only ~13–20% of cases; most support is deletion, least is stewardship/legacy; workarounds often violate ToS. *Connection:* "dispossessing" — transferring a system's understanding to heirs/maintainers — is an acknowledged underserved need; Strata's provenance+concepts could make codebase succession a designed feature rather than an accident.

## 4. Dreaming overview

### Lenses used (all disjoint from run 1)

1. **Geological deep time** — the project's *name* as metaphor taken literally: strata = sedimentary layers of meaning; unconformities, index fossils, metamorphism, fossilization, erosion.
2. **Memory techniques** — method of loci, oral tradition, mnemonic architecture; memory as *technique* not storage.
3. **Collective/indirect coordination** — stigmergy, swarm logic, pheromone traces; the fact store as environment rather than database.
4. **Organism/body** — MAPE-K autonomic loops, interoception/proprioception, homeostasis; the analysis system as a body that senses and maintains itself.
5. **Mortality/end-of-life** — digital legacy, estate planning, last wills, succession; what happens to understanding when stewards leave or systems die.
6. **Epidemiology** — change/defect propagation as contagion over contact networks; superspreaders; contact tracing.
7. **Epistemology of confidence** — calibration, metacognition, the auditor auditing the auditor.
8. **Craft/vocation** — guilds, journeyman's notebooks, gardening vs. inspecting, kintsugi, wabi-sabi.
9. **Linguistics** — endangered languages, pidgins/creoles, grammars as living species.
10. **Play** — speedruns, tasting menus, ARGs, sonification (with a real accessibility use).

### Range of possibilities

~35 ideas (ledger §10), including genuinely strange ones: *the séance query* (querying deleted code as a feature), *semantic composting* (managing decay as nutrient), *the ensō of understanding* ("fully understood" as a direction, not a state), *architecture sonification for blind developers*, and *Strata as gardener rather than inspector*.

### Constraint suspension

Same protocol as run 1: feasibility, cost, and fit were bracketed during generation; the MAPE-K/organism and stigmergy framings deliberately violate the current "CLI batch tool" posture to test whether the violation reveals something.

## 5. Developed possibilities

Six directions, chosen for diversity: three grounded-to-ambitious, two ambitious, one speculative. None duplicates a run-1 direction, though several connect to them.

### E1 — Epistemic Calibration (the auditor's auditor)

**Concept.** Strata's facts carry certainty labels and provenance, but nothing measures whether those labels are *calibrated* — whether "high certainty" facts are actually right more often than "low certainty" ones. This direction builds the meta-layer: differential evaluation of Strata's own producers against ground truth (compiler outputs, SATE-style benchmarks, oracle-based testing), producer-agreement matrices, and calibration curves per producer/analysis/language. The product is not more facts but *trustworthy metadata about facts* — "this producer is 94% precise on C switch statements and 61% on Rust async."

**Connection.** Evidence-first demands honest uncertainty; calibration makes honesty *measurable*. The literature strongly supports the need: a 2023 JSS study of six Java static analyzers found "little to no agreement" and "low precision"; NIST SATE V showed tools differ enormously per bug class; 2024 ACM work found 38 real defects inside state-of-the-art analyzers using automated oracles. Nobody measures whether a tool's *stated* confidence matches its *observed* accuracy — Strata is positioned to.

**What would need to be true.** Ground-truth sources per language (compiler-backed producers — LT1 — are the natural oracle); a benchmark corpus with known answers; calibration metrics that respect variants (precision may differ per configuration).

**Benefits/risks.** Benefits: turns "trust us" into "measure us"; producer scorecards guide users to reliable analyses; disagreements between producers become quantified evidence rather than noise. Risks: calibration requires ground truth that is itself incomplete; Goodhart risk if producers optimize for benchmark scores; could expose the project's own analyses as weak (which is the point, but politically real).

**Stages.** (a) producer-agreement report over corpus pilots (cheap — facts already comparable); (b) differential evaluation harness vs. one compiler backend; (c) calibration fields on fact provenance; (d) published per-producer precision profiles.

**Experiment.** Run two existing frontends' outputs over the same fixture corpus; measure agreement rates per fact family; publish the disagreement map as a `strata calibration` report prototype.

**Speculation:** grounded near-term for (a); the full calibration layer is ambitious.

### E2 — Intent Layer / Digital Estate (rationale bound to entities)

**Concept.** The archaeology research (run 1 §3.1) showed developers' #1 use of history is recovering *rationale* — "why is this this way?" Design-rationale capture has a 40-year literature (QOC, IBIS, DRL, Toulmin) and consistently failed because rationale lived in wikis/meetings, divorced from the code it explained. This direction binds *intent* to entities as first-class facts: decisions, rejected alternatives, and their justifications attached to the entities they concern, with provenance and validity intervals — so rationale travels with the code through renames, moves, and refactors (via LT6 entity matching). The far-future extension, informed by digital-legacy research: **codebase estate planning** — structured succession artifacts ("what the next maintainer must know, in priority order, with evidence") generated from intent facts, concept definitions, and coverage data.

**Connection.** `strata.toml` `[concepts] paths` already lets projects declare local concept definitions; comments are already extracted into `SemanticFile`. Intent facts are a natural fact family. The HCI legacy research shows the need is real and underserved — and that *relationship/values-based* planning beats *asset-inventory* planning, suggesting intent should be captured as narrative-with-evidence, not just structured fields.

**What would need to be true.** An intent-fact schema (decision/alternative/criterion/actor/time); UX light enough that capture doesn't become the burden that killed QOC tools; entity-identity stability so intent survives refactors; a stance on intent decay (does a 10-year-old rationale still bind?).

**Benefits/risks.** Benefits: the deepest possible onboarding/on-succession artifact; AI agents gain access to *why*, not just *what*; due-diligence "key-person risk" becomes partially computable. Risks: rationale capture may still fail socially even with perfect tooling; stale intent can mislead worse than no intent (needs temporal validity); privacy — intent may contain sensitive context.

**Stages.** (a) `intent` fact family + TOML annotation format (concept-file precedent); (b) intent-aware `explain_entity` payloads; (c) succession report generator; (d) integration with issue trackers/ADRs as imported evidence.

**Experiment.** Interview 3–5 maintainers of an unfamiliar legacy project: "what would you want a tool to tell you about why this code is this way?" Compare answers to a minimal intent schema.

**Speculation:** grounded near-term for the fact family; estate-planning product is ambitious.

### E3 — Stereoscopic Semantics (two-eyed seeing)

**Concept.** Strata currently lowers each frontend's output into one canonical `SemanticFile`. The far-future version keeps *multiple competing semantic models per entity* — tree-sitter syntax view, compiler-backed type/reference view, ecosystem-model view — and treats their *agreement and disagreement* as the primary signal. Like binocular vision producing depth from parallax, or "two-eyed seeing" in Indigenous epistemology (holding two perspectives simultaneously), understanding emerges from the *difference* between views, not from any single view. Where they agree: high-confidence facts. Where they diverge: the divergence itself is a finding — "the compiler sees a virtual call here; the syntax frontend sees three candidates; the ecosystem model knows this is a plugin boundary."

**Connection.** LT1 already plans compiler-backed producers that "coexist with syntax-only facts without silently replacing them" — this direction makes coexistence *structural* rather than additive. It also challenges a quiet assumption in the docs: that there is one canonical semantic model per file (`SEMANTIC_SCHEMA_VERSION`, singular). The multi-representation architecture already embraces plurality across *levels*; this extends plurality *within* a level.

**What would need to be true.** Provenance must distinguish "same fact, two producers agree" from "one producer's fact"; disagreement needs a fact type (or derivation pattern) of its own; UI/query must render parallax, not just consensus; LT1 producer maturity for at least one language.

**Benefits/risks.** Benefits: converts the hardest problem (semantic ambiguity) into the most informative signal; producer diversity becomes an asset rather than a maintenance burden; unknowns become *located* — disagreement marks exactly where understanding is thinnest (ties to run-1 D2). Risks: doubles semantic-model complexity; consumers may drown in divergence; risk of false precision if disagreements are presented without context.

**Stages.** (a) producer-pair agreement facts on fixtures (needs only two existing producers); (b) `strata stereo` disagreement report; (c) canonical-model schema supporting parallel views; (d) UI parallax rendering.

**Experiment.** Pick one entity family where two producers already overlap (e.g., call edges from tree-sitter vs. a future go/types producer, or Rust symbols vs. rustdoc JSON); measure raw agreement rate and characterize the disagreement taxonomy.

**Speculation:** ambitious; the disagreement taxonomy alone would be a valuable research artifact.

### E4 — Stigmergic Fact Ecology (evidence with half-lives)

**Concept.** Reimagine the fact store as an *environment* rather than a database. Facts are pheromone traces: they are laid down by analyses, they decay unless reinforced (re-validated or re-derived), and their *strength* encodes recency and corroboration. Analyses don't need a central scheduler deciding what to run — they respond to local traces: an entity with stale high-impact facts attracts re-analysis; corroborating producers reinforce a trail; contradicted facts evaporate fastest. The MAPE-K loop (monitor=producers, analyze=analyses, plan=scheduler, execute=invalidation) is replaced by stigmergic coordination where *the state of the evidence itself* directs work.

**Connection.** Stigmergy is empirically observed in open-source coordination (the artifact itself coordinates work); Grassé's original framing and Heylighen's decay semantics map cleanly onto facts with `created_at`, revision, and producer provenance. Run-1 D6 (vital signs) gets an engine: ecosystem health metrics become *population dynamics* of the fact ecology.

**What would need to be true.** A decay/reinforcement model for facts (half-lives per fact family — some facts are eternal, some evaporate); scheduler that reads trace-strength rather than (or alongside) declared dependencies; honesty about what decay means ("not recently verified" ≠ "false").

**Benefits/risks.** Benefits: incremental computation becomes self-organizing; resource budgets allocate to where evidence is weakest; stale-belief problems (run-1's agent-memory risk) get a structural answer. Risks: decay semantics are subtle and easy to get wrong; could deprioritize expensive-but-valuable deep analyses; adds a second coordination mechanism alongside the pass contract — conceptual overhead.

**Stages.** (a) staleness/half-life fields on facts + a `strata freshness` report (pure aggregation); (b) decay-aware invalidation hints; (c) stigmergic scheduling experiments on corpus pilots; (d) ecology metrics (fact population dynamics).

**Experiment.** Compute a "freshness terrain" over an existing fact DB: which fact families are oldest, least-corroborated, most load-bearing? Does the terrain predict where re-analysis would change conclusions?

**Speculation:** ambitious framing; (a) is grounded and cheap.

### E5 — Superspreader Epidemiology (tracing contagion through the semantic graph)

**Concept.** Model change and defect propagation as an epidemic over Strata's semantic contact network. Every entity is a node; calls, imports, data-flow, build dependencies, and variant co-occurrence are transmission routes. A change (or a fault) has an R₀ — expected number of downstream entities affected. "Superspreader functions" are entities through which change/defect propagates disproportionately. Contact tracing works backward: given an observed regression, rank the likely originating changes by transmission-path likelihood.

**Connection.** The literature directly supports this: SIR epidemic models have been applied to software change-impact propagation since 2011; the K3B stochastic model correlates with real change data; ImpactScale improved fault prediction >50% at fixed effort; and a 2026 arXiv paper models fault spread among concurrent agent-authored PRs as a branching process over file-contention — finding that 42.5% of agent changes sit in repos below the propagation threshold. Strata's call graphs, data-flow edges, build graphs, and variant tags are precisely the contact network these models need — and agent-authored code makes the question urgent.

**What would need to be true.** Transmission probabilities per edge type (calibration problem — ties to E1); longitudinal change data (LT6/LT13); validation against observed regressions; careful hedging — models predict *risk concentration*, not specific bugs.

**Benefits/risks.** Benefits: change-review prioritization ("this PR touches a superspreader"); regression triage ("the fault likely entered via these 3 paths"); agent-era code review (which changes to scrutinize when hundreds land daily). Risks: epidemic models can produce false precision; network topology ≠ actual transmission; misuse could justify ignoring low-R₀ changes that still matter.

**Stages.** (a) static "centrality" report over existing graphs (cheap — graph library exists); (b) transmission-probability calibration on corpus history; (c) change-impact forecasts with explicit uncertainty; (d) agent-PR contention overlays (the 2026 paper's approach, on Strata facts).

**Experiment.** On a corpus project with git history: compute entity centrality metrics, then check whether historically-buggy regions correlate with high-centrality entities. Null result is also informative.

**Speculation:** grounded-to-ambitious; the epidemiological framing is novel for this project but the underlying CIA problem is well-studied.

### E6 — The MAPE-K Organism (interoception for the analysis system)

**Concept.** IBM's autonomic computing defined the MAPE-K loop — Monitor, Analyze, Plan, Execute over a shared Knowledge base — as the reference architecture for self-managing systems. Strata already *is* a MAPE-K system for understanding software: producers monitor source, analyses analyze facts, the fact store is the knowledge base, invalidation executes updates. This direction names what exists and pushes one step further: the system gains *interoception* — a model of its own state (which analyses are stale, which producers are failing, which regions have decaying coverage, which questions the corpus can't answer) — and uses that self-model to plan its own work within budgets. Not autonomy for its own sake: a body that knows where it's injured allocates healing resources.

**Connection.** The pass contract already declares inputs/outputs/invalidation/budgets — the "knowledge" of the loop. `strata passes` exposes the registry. What's missing is the *self-model*: facts about the analysis system itself (coverage, staleness, failure rates, yield per analysis). This is run-1's meta-Strata idea given its architectural precedent.

**What would need to be true.** Self-model facts (facts about analyses — the fact store analyzing itself); budget-aware scheduling; a decision about how much autonomy is acceptable (probably: recommend, don't auto-execute, initially).

**Benefits/risks.** Benefits: analysis resources flow to weakness automatically; failure modes become visible ("the C frontend hasn't successfully parsed in 3 weeks"); long-running corpus deployments become self-maintaining. Risks: self-referential complexity; a buggy self-model could misallocate everything; the "organism" metaphor could encourage over-automation against the project's careful evidence-first posture.

**Stages.** (a) self-model facts + `strata health` report (pure aggregation over existing telemetry); (b) staleness-driven re-analysis *recommendations*; (c) budget-aware scheduling experiments; (d) closed-loop operation on corpus pilots.

**Experiment.** Instrument one corpus pilot: log every producer run (success/failure/yield); produce a self-health report; ask whether the report would have changed any decisions.

**Speculation:** the framing is speculative-far; stage (a) is grounded and cheap. This is the "what kind of thing is Strata" answer: potentially an organism, definitely currently a library.

## 6. Idea evolution

- **Run-1 seeds revisited:**
  - *Digital Paleontology (run-1 D4)* → mutated into **Endangered Grammars** this run: preservation literature (Software Heritage) clarified that bits are cheap, *living interpreters and oral context* are the bottleneck — so the capsule's most valuable contents are the frontend/grammar/concept stack, not the fact rows. Evolution preserved; emphasis shifted.
  - *Vital Signs (run-1 D6)* → split: population-dynamics framing went to **Evidence Ecology (E4)**; the epidemiological transmission framing went to **Superspreader Epidemiology (E5)**. Two different math (ecology vs. contagion) for two different questions (health of evidence vs. spread of change).
  - *Agent memory (run-1 D1)* → the failure mode identified there (stale beliefs ossifying) is answered structurally by **E4's decay semantics** and **E1's calibration** — inherited "facts" would carry freshness and measured reliability.
  - *Semantic Referee (run-1 D5)* → **Epidemiology (E5)** is its dynamic counterpart: the referee judges a change's *equivalence*; epidemiology predicts its *reach*.
- **New combinations:**
  - Stigmergy (biology) × fact store (project) → E4.
  - MAPE-K (IBM autonomic computing, 2001-era) × pass contract (observed) → E6 — the project's architecture independently reinvented a known pattern; naming it connects Strata to a literature.
  - Design rationale (40-year failed field) × entity-bound provenance facts → E2 — the substrate rationale tools always lacked.
  - Epidemic models (2011–2026 literature) × semantic graphs → E5 — the contact network already exists in Strata's graph library.
  - Calibration literature (SATE, JSS 2023, oracle papers) × certainty labels → E1.
- **Set aside (seeds preserved):**
  - *Sediment core / index fossils / unconformities* — the geological metaphor is beautiful but mostly re-skins the temporal model (LT6/LT13); kept as a *narrative framing* for history features rather than a direction. Unconformity (gaps in the record) is a genuinely nice unknowns-report idea — folded into run-1 D2's lineage.
  - *Memory palace / method of loci* — the technique is real and powerful, but its value is for *human* memory; Strata's users increasingly include agents that don't have visual cortex. Kept as inspiration for spatial/structured context bundles; the "palace" UX is speculative.
  - *Kintsugi / wabi-sabi* — aesthetics of repair and impermanence; useful as *design values* (honor scars, accept senescence) but not directions. Folded into closing synthesis as tempering counterweights to optimization thinking.
  - *Ship of Theseus* — entity identity is literally LT6's problem; the philosophical framing (identity under constant replacement) is a nice name for the entity-match research agenda but adds no new mechanism.
  - *Sonification* — real accessibility benefit for blind developers navigating structure, but premature before the semantic graph stabilizes; strong ledger candidate for Phase 3+.
  - *Speedrun/tasting menu/ARG* — playful onboarding surfaces; charming but thin without a user base.
  - *Semantic mycelium / Byzantine consensus* — federation ideas already covered by run-1's "Strata Societies"/"Frontier Map"; no new mechanism.
  - *Green understanding / slow software* — carbon-aware analysis budgets is a genuinely interesting constraint (cached understanding saves recompute) but premature; noted as a future budget dimension.
  - *The séance query / ghost layer* — querying deleted entities is just historical identity made navigable; evocative name, real mechanism already in LT6.
  - *Interlingua/pidgin* — the canonical model as contact language is a nice reframe of LT11 interchange adapters; no new mechanism.
  - *Compost* — decay management folds into E4's half-life model.
  - *Release liturgy / architecture ritual* — ceremonies are UX, not substrate; noted.
- **Return to earlier phases:** the stigmergy search (Phase 2) caused the biggest Phase-3 expansion (E4 and its mutations); the MAPE-K search happened in Phase 5 but its result was strong enough to promote E6 to a developed direction — a Phase-5→Phase-6 return, tracked here.

## 7. Research and evidence

### What the research established

- **Static-analysis tools disagree and underperform stated expectations.** JSS 2023 (six Java SATs: "little to no agreement," low precision); NIST SATE V (14 analyzers, per-bug-class variance); ACM 2024 oracle study (38 defects inside CSA/GSA/Pinpoint). *Supports E1 — and shows the field measures precision but not calibration of stated confidence.*
- **Design-rationale capture has a 40-year record of partial failure.** QOC/IBIS/DRL/Toulmin models surveyed (ACM Computing Surveys 2024; Regli/Atwood/Sun 1997); ConDec and ADMentor show modern tools still bolt rationale onto Jira/Git/IDE as a *separate* concern. *Supports E2's premise that binding rationale to code entities is the unmet need — and warns that capture burden, not representation, is the historical failure mode.*
- **MAPE-K is the canonical self-adaptation architecture.** IBM autonomic computing; formal templates exist (ACM TAAS); the Knowledge base is explicitly "the center." *Supports E6's claim that Strata's architecture already instantiates the pattern — the self-model is the missing K-content.*
- **Change/defect propagation is epidemic-modelable and empirically correlated.** SIR-based CIA model (2011); K3B stochastic model correlating with real OO-system change data (2018); ImpactScale improving fault prediction >50% at fixed effort (ICSM 2011); 2026 arXiv branching-process model of fault spread across concurrent agent-authored PRs (33k PRs, 2.7k repos). *Supports E5 — and dates the question: agent-authored code makes propagation modeling urgent.*
- **Stigmergy is empirically observed in software coordination.** Crowston/Howison/Bolici CSCW work; Heylighen's decay semantics; web-2.0 stigmergy model. *Supports E4's premise that artifact-mediated coordination is real, not just biological metaphor.*
- **End-of-life data support is broadly absent.** Digital-legacy SLR (ACM 2024); CHI 2026 interviews; platform environmental scan (~13–20% sanctioned support, mostly deletion, least stewardship). *Supports E2's estate-planning extension and run-1 D4's preservation framing.*
- **Language preservation bottlenecks are interpretive, not bit-level.** Software Heritage's own assessment; COBOL/ICL preservation communities centered on running compilers and oral history. *Sharpens run-1 D4: capsules must preserve the interpretive stack.*

### What it did not establish

- Whether calibration metrics would change user behavior or just produce interesting reports (E1).
- Whether developers will capture intent even when binding is cheap — the historical failure was social, not technical (E2).
- Whether disagreement between producers is *informative* or just *noisy* in practice (E3 — the experiment decides).
- Whether decay/half-life semantics can be tuned without creating perverse incentives (E4).
- Whether epidemic models beat simpler centrality metrics on real regression data (E5).
- Whether self-modeling pays for its complexity (E6).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations above; observed repo state including the new pass-contract registry.
- **Inference:** that Strata's fact envelope is sufficient substrate for decay/calibration/ecology semantics; that producer disagreement is currently common enough to be signal; that MAPE-K mapping is more than metaphor.
- **Speculation:** every "organism/ecology" framing beyond the mathematical models; all product horizons; the claim that agents need epistemic memory *and* freshness semantics (plausible, untested).

## 8. Risks, tradeoffs, and open questions

### Technical

- **Two coordination mechanisms** (pass contract + stigmergy) could conflict; E4 must clarify whether decay complements or replaces dependency-driven invalidation.
- **Calibration needs ground truth** — circular if Strata is both measurer and measured; compiler backends (LT1) are the honest oracle but don't exist yet for most languages.
- **Stereoscopic semantics doubles model complexity** at exactly the moment contracts are still stabilizing — sequencing risk.
- **Epidemic models risk false precision** — the literature itself warns models correlate but don't predict individual faults.

### Social / ethical / privacy

- **Intent capture privacy:** rationale may contain sensitive context (why a feature was killed, personnel issues); intent facts need access control the current fact store lacks.
- **Calibration publication:** per-producer scorecards could become a blame instrument; needs careful framing as *measurement*, not judgment.
- **Estate planning/succession:** "dispossessing" raises consent questions — whose intent gets recorded, who can query it, what happens to departing employees' rationale.
- **Agent-era epidemiology:** the 2026 fault-spread paper implies agent swarms need contention-aware review; Strata could enable both defense (spot superspreaders) and offense (targeted fault injection) — dual-use consideration.

### Environmental

- **Green understanding:** every re-derivation costs compute; cached/calibrated understanding has a carbon argument — worth noting as a future budget dimension, not a current claim.

### Open questions run 2 adds

1. Is Strata a *library* of understanding or a *weather system* of it? (E4/E6 push toward the latter.)
2. Does the project want its certainty labels audited? (E1 is the only direction that could embarrass the project — and the only one that makes "evidence-first" falsifiable.)
3. Is rationale/intent in scope, or does Strata deliberately stay at the *what* layer? (E2 is the deepest departure from current scope.)
4. How many "truths" per entity is too many? (E3 challenges the singular canonical model.)

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| F1 | Producer-agreement/disagreement report over fixture corpus | E1, E3 | Low (facts exist) | Whether multi-producer divergence is signal or noise; baseline for calibration |
| F2 | `strata freshness` staleness terrain over an existing fact DB | E4 | Low (pure aggregation) | Whether evidence decay is measurable and where it concentrates |
| F3 | Centrality metrics over existing call/build graphs; correlate with git-history bug regions | E5 | Low-medium | Whether superspreader structure predicts real change pain |
| F4 | Self-health report from producer telemetry on one corpus pilot | E6 | Low | Whether the system can see its own failures |
| F5 | Intent-schema interview study with legacy maintainers | E2 | Low (conversations) | Whether rationale capture demand survives contact with reality |
| F6 | Disagreement taxonomy: characterize *how* two producers diverge on one language | E3 | Medium | Whether stereoscopic semantics has a learnable structure |
| F7 | Succession-report prototype: "what the next maintainer must know" from concepts+coverage+intent | E2 | Medium | Whether estate-planning output is coherent without intent facts |

**Dependencies:** LT1 compiler backends (E1 ground truth, E3 second view); LT6 temporal identity (E2 intent survival, E5 history); LT13 history storage (E5 validation); pass-contract scheduler (E4/E6 coordination).

## 10. Idea ledger (run 2)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Epistemic Calibration | Measure whether certainty labels match observed accuracy; producer scorecards | Calibration literature + evidence-first | **Developed (E1)** |
| 2 | Intent Layer / Digital Estate | Rationale bound to entities; codebase succession planning | QOC/IBIS literature + digital-legacy HCI | **Developed (E2)** |
| 3 | Stereoscopic Semantics | Multiple competing models per entity; disagreement as signal | Two-eyed seeing + LT1 producers | **Developed (E3)** |
| 4 | Stigmergic Fact Ecology | Facts as decaying pheromone traces coordinating analyses | Stigmergy research + fact store | **Developed (E4)** |
| 5 | Superspreader Epidemiology | Change/defect propagation as epidemic over semantic graph | SIR/K3B/ImpactScale + agent-PR paper | **Developed (E5)** |
| 6 | MAPE-K Organism | Self-modeling analysis system; interoception for understanding | Autonomic computing + pass contract | **Developed (E6)** |
| 7 | Endangered Grammars | Living archive for dying languages; preserve interpreters not bits | Software Heritage + COBOL preservation | Evolving — sharpens run-1 D4 |
| 8 | Memory Palace | Method-of-loci structures generated from semantic fabric | Yates/SEP mnemonic research | Set aside — human-centric; agents lack visual cortex |
| 9 | Sediment Core | Vertical slices through fact-history; project's geology readable | Geological metaphor (project name) | Set aside — re-skins temporal model; unconformity idea noted |
| 10 | Index Fossils | Entities that date a revision precisely (biostratigraphy of code) | Geology metaphor | Set aside — cute, thin mechanism |
| 11 | Unconformity | Gaps in the fact record as first-class findings | Geology metaphor | Evolving — folds into unknowns reporting |
| 12 | Metamorphic Petrology | Classify changes as metamorphic (structure-preserving) vs. sedimentary (accretive) | Geology metaphor | Set aside — interesting diff taxonomy, thin |
| 13 | Ghost Layer / Séance Query | Query deleted/renamed entities across time | Historical model + playful framing | Combined → LT6 territory |
| 14 | Ship of Theseus Engine | Entity identity as philosophy problem made explicit | Philosophy + LT6 | Set aside — framing only, no new mechanism |
| 15 | Two Truths Protocol | Paraconsistent holding of permanently disagreeing models | Stereoscopic mutation | Combined → E3 |
| 16 | Kintsugi Architecture | Repair scars honored as gold seams; anti-rewrite stance | Craft philosophy | Set aside — design value, not direction |
| 17 | Wabi-Sabi Codebase | Gardens not cathedrals; impermanence as design value | Craft philosophy | Set aside — tempering counterweight |
| 18 | Ensō of Understanding | "Fully understood" as direction not state | Zen philosophy | Set aside — closing-synthesis material |
| 19 | The Gardener | Strata tends (prunes/composts/grafts) rather than inspects | Craft reframe of analyzer role | Evolving — nice product posture for far-future |
| 20 | Semantic Compost | Dead code/deprecated paths as managed nutrient layer | Ecology + senescence | Combined → E4 decay model |
| 21 | Mycelial Network | Underground connections between projects via shared concepts/libs | Ecology metaphor | Set aside — run-1 federation ideas cover it |
| 22 | Byzantine Consensus | Federated instances agreeing on external facts | Distributed systems | Set aside — governance unresolved |
| 23 | Interlingua/Pidgin | Canonical model as contact language between tools | Linguistics + LT11 | Set aside — reframe of interchange adapters |
| 24 | End-of-Life Itinerary | "Last train" knowledge transfer before sunset | Digital legacy + E2 | Combined → E2 |
| 25 | Proprioceptive Drift | Gap between declared architecture and observed structure | Body metaphor + architecture drift | Evolving — overlaps LT6 drift detection |
| 26 | Sonification | Architecture as music; sonic navigation for blind developers | Accessibility + data sonification | Set aside — premature; strong future candidate |
| 27 | Speedrun/Any% | Fastest verified onboarding route through a codebase | Gaming + onboarding | Set aside — needs user base |
| 28 | Tasting Menu | Curated evidence-backed "dishes" of a codebase's concepts | Gastronomy + playful UX | Set aside — charming demo of concepts |
| 29 | Release Liturgy | Evidence-informed ceremonies for releases/architecture reviews | Ritual studies | Set aside — UX not substrate |
| 30 | Green Understanding | Carbon-aware analysis budgets; cached knowing saves compute | Sustainability + compute cost | Set aside — future budget dimension |
| 31 | The Bard/Oral Tradition | Rationale captured as it happens, preserved as narrative | Oral tradition + E2 | Combined → E2 |
| 32 | Time-Lapse | Fact store rendered as documentary of architectural growth | Film/documentary | Set aside — visualization of LT6 |
| 33 | Negative Space/Ma | Designing for the gaps; what's absent as queryable | Japanese aesthetics + unknowns | Evolving — folds into D2 lineage |
| 34 | Cartographer's Confession | Every map admits its projection; UX renders provenance warnings | Cartography + evidence-first | Evolving — cheap UX principle everywhere |
| 35 | Meta-Strata | The fact store analyzing the analysis system itself | Self-reference + E6 | Combined → E6 |

## 11. Closing synthesis

### What run 2 adds to run 1's picture

Run 1 concluded Strata's deepest asset is *epistemic infrastructure* — durable, auditable accounts of software understanding. Run 2 asked a different question — *what kind of thing is Strata?* — and found the answer richer than "tool":

- **Strata is already a MAPE-K system** (E6) — it just doesn't know it yet. Naming the pattern connects it to 25 years of autonomic-computing literature and clarifies the one missing piece: a self-model.
- **Strata's fact store is already a stigmergic environment** (E4) — analyses could coordinate through decaying traces rather than central scheduling, the same way the open-source projects Strata analyzes already self-organize.
- **Strata is the substrate design-rationale tools always lacked** (E2) — 40 years of QOC/IBIS failed on capture burden and divorce from code; entity-bound intent facts with provenance are the missing piece.
- **Strata can be the first tool to audit its own confidence** (E1) — the literature proves tools disagree and underperform; nobody measures whether *stated* certainty is *earned*. Calibration makes "evidence-first" falsifiable — the project's core value becomes testable.
- **Strata's graphs are already epidemic contact networks** (E5) — and agent-authored code (2026 research) makes propagation modeling urgent rather than academic.

### The deepest tension run 2 surfaced

Run 1's tension was substrate-vs-breadth. Run 2 adds a second: **library vs. organism**. Every developed direction this run pulls toward the organism pole — self-modeling, decaying evidence, self-coordinating analyses, calibrated self-knowledge. The organism pole is where the poetry is (interoception, pheromones, ecology) and also where the risk concentrates: self-referential systems fail in ways libraries don't, and "the system maintains itself" is exactly the kind of claim evidence-first exists to prevent over-trusting. The resolution is probably staged: organism *aspiration*, library *discipline* — self-models that recommend rather than act, calibration that measures rather than assures.

### What to keep in view

1. **Calibration is the sleeper pick.** E1 is the only direction that can prove the project's core value or embarrass it. It is also the cheapest to start (producer agreement needs no new infrastructure) and the most honest.
2. **The MAPE-K naming is free value.** Recognizing the existing architecture as a known pattern costs nothing and connects Strata to a literature, a vocabulary, and formal-methods tooling it didn't know it had.
3. **Intent/rationale is the deepest human need** the archaeology research keeps confirming — and the direction most likely to be socially blocked even if technically solved. Worth the interview experiment before any schema work.
4. **Stereoscopic semantics is the most assumption-challenging** — it asks whether "one canonical model" was ever the right invariant. The disagreement taxonomy experiment is cheap and could reframe the entire frontend strategy.
5. **Run 1 + run 2 converge on one meta-lesson:** Strata's far-future isn't more analyses — it's *the analysis of analysis itself*: calibration, ecology, self-model, disagreement. The recursive turn may be the project's actual destination.

### Handoff notes

- **What was done:** second full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-2.md`. Read-only inspection plus `git log`/`git diff`/`git status` for repo state. No code executed; only `docs/` written.
- **What was inspected:** all run-1 materials plus ~15 new merged PRs (Makefile/CMake/Meson/package.json deepening; `core::passes` registry).
- **What remains:** all six developed directions are proposals. Cheapest probes: F1 (producer agreement), F2 (freshness terrain), F4 (self-health report) — all aggregation over existing facts.
- **Where to look:** run-1 report for the epistemic-infrastructure framing; this report for organism/ecology/calibration framings; LT1/LT6/LT13 for the contract prerequisites.
- **Uncertainty:** same as run 1 plus new uncertainties about whether self-modeling and decay semantics are worth their complexity — flagged in each direction's stop criteria.

---

*Second exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness.*

**Last updated:** 2026-12-09
