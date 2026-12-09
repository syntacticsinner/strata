# Project Dreaming, Run 6: The Rosetta for Machine Minds — Strata at Civilizational Scale

**Date:** 2026-12-09
**Type:** Exploratory report (sixth run; not a roadmap, decision record, or commitment)
**Scope:** Fresh possibility-space exploration; deliberately at the furthest horizon — the post-source-code world, civilizational deep time, substrate-level generalization, regulated infrastructure, and the dark matter of computation
**Relationship to runs 1–5:** [Run 1](project-dreaming-far-future-2026-12-09.md) = epistemic infrastructure. [Run 2](project-dreaming-far-future-2026-12-09-run-2.md) = organism/ecology. [Run 3](project-dreaming-far-future-2026-12-09-run-3.md) = the forge. [Run 4](project-dreaming-far-future-2026-12-09-run-4.md) = translator. [Run 5](project-dreaming-far-future-2026-12-09-run-5.md) = earth-systems instrument. Run 6 asks what remains when the instrument is pointed at *civilization itself*: the substrate is shifting from human-legible source to machine artifacts, knowledge must survive civilizational timescales, and the domain of "things with meaning" exceeds software.

## 1. Executive summary

**The project's apparent core.** Unchanged: Strata is a software-understanding platform — typed provenance-carrying facts over six language frontends, build-model parsers, variants, analyses, concepts, and a v1 plugin runtime. Repo state unchanged since run 2 (HEAD `98af828`).

**The most important possibilities discovered.** Run 6's lenses were the farthest from the project's current frame yet — civilizational deep time, the post-source-code transition, regulated infrastructure, and substrate generalization. The discoveries:

- **The substrate shift is happening now, measurably.** AI-authored code is no longer speculative: Google reports 75% of new code AI-generated; Meta projects ~50% of development within a year; pooled OSS commit analysis shows AI-attributed commits rising from ~0% (2024) to ~29% (late 2026); SIG's 30,000-system benchmark tracks AI code at 1.9% of production code but growing. Provenance conventions are emerging organically (Linux kernel `Assisted-by:` trailers, `Co-authored-by:` bot accounts). Strata's authorship-provenance capability isn't a far-future dream — it's a near-term gap.
- **The deep-time knowledge problem is a real field with 40 years of work.** The Human Interference Task Force (1980) framed the 10,000-year communication problem; "relay systems" refresh messages every ~250 years; ANDRA runs a memory-preservation project; the core insight is that *language and society change faster than markers decay*. Strata's contribution could be the semantic layer — not just "danger buried here" but "this system meant X, here's how to read it, here's what decays first."
- **Shearing layers is a universal decomposition primitive.** Frank Duffy/Stewart Brand's six rates of change (site→structure→skin→services→space plan→stuff) describe how every artifact tears itself apart at different rates. For Strata: facts have natural decay rates; separating fast facts (volatile state, generated code) from slow facts (architecture, invariants, provenance) could be a first-class analytical primitive — and "shear stress" (where fast layer tears against slow) is technical debt's formal description.
- **Software is becoming regulated infrastructure.** The EU Cyber Resilience Act (enforcement 2027), NIS2, NIST SSDF, and EU AI Act now require *evidence* — technical documentation dossiers, risk assessments across the lifecycle, records not attestations. Strata's provenance-first facts could auto-generate compliance evidence — the audit substrate for regulated software.

**The central opportunity or question.** Five runs asked what Strata can tell, remember, do, translate, and read. Run 6 asks the civilizational question: *what is Strata when software itself is no longer the substrate — when code is machine-authored, knowledge must survive generations, and "things with meaning" exceeds software?* The deepest version: Strata as **the semantic infrastructure for the post-source-code world** — the Rosetta that translates between human intention and machine artifact, the ark that preserves understanding across deep time, the audit substrate for regulated computation, and eventually the epistemic platform for any formal system with meaning.

## 2. Project understanding

### What was inspected

- All materials from runs 1–5 plus this run's report.
- `git log`/`git status` — HEAD unchanged at `98af828`; only dreaming reports untracked.

### Project model (carried forward)

- **Observed:** Six frontends → canonical `SemanticFile`; cross-language call graphs, concept classification, semantic diff, variants, fact store with provenance/certainty; plugin runtime v1; `strata-entities/1` export; build-model parsers including compile_commands.json.
- **Documented:** "No universal IR" decision; cross-language boundary modeling (LT5); LT1 compiler-backed producers; LT11 interchange adapters; LT6 temporal identity proposed.
- **Inferred:** The substrate's generality (facts about *anything* with provenance and certainty) is what makes civilizational framings possible — the same machinery that tracks "this function calls that function" could track "this code was AI-authored with confidence X" or "this fact decays in Y years" or "this system complies with regulation Z."
- **Unknown:** Whether the project wants any of these directions; whether the fact model can represent non-software domains; whether provenance tracking extends to AI authorship; whether LT6 temporal identity is on the roadmap.

### New assumption for this run

User asked for "vastly more ambitious, maybe even farther off" — this run deliberately adopts framings (post-source-code, civilizational deep time, substrate generalization, regulated infrastructure, dark matter) that would be absurd as product requirements but generative as *destiny-level* directions. The test remains: which produce mechanism vs. which remain metaphor?

## 3. Inspiration research

Four searches in domains disjoint from all previous runs.

### 3.1 The post-source-code transition — AI authorship is measurable now

- **SIG State of Software 2026** (30,000 systems, 400B LOC benchmark): AI-generated code = 1.9% of enterprise production code (detected, likely understated); stylometric detection >95% accuracy for Java/C#/Python.
- **DX Q1 2026 research**: ~30% of merged code is AI-authored across the developer population.
- **Google**: 75% of new code approved by engineers is AI-generated (April 2026), up from 50% the prior fall.
- **Meta**: ~half of development AI-done within a year (Zuckerberg, 2025).
- **DEV.to 62-repo study** (860K commits, 2023–2026): AI-attributed commits rose from ~0.01% (2024Q4) to ~29% pooled (2026Q4); median project 9%; detection via `Co-authored-by:` trailers, bot accounts, `Assisted-by:` declarations (Linux kernel convention), markers.
- **JSS 2026 paper**: LLM-generated code/comments detectable in repos; proportions vary by repo type and over time; likely-LLM code decreased in some repos, increased in tests/comments.
- *Connection:* the substrate shift is *measurable and underway*. Provenance conventions are emerging organically but inconsistently — Strata's typed-fact provenance could standardize authorship facts: "this entity was AI-authored (confidence, tool, session)," "this change was human-reviewed," "this artifact derives from model X."

### 3.2 The deep-time knowledge problem — nuclear waste markers and HITF

- **Human Interference Task Force (HITF, 1980–84)**: tasked with warning future generations for 10,000 years not to intrude on nuclear waste repositories; concluded "significant reductions in likelihood of human interference could be achieved for perhaps thousands of years" through communication; recommended repositories be "unattractive targets for war, sabotage, or terrorism."
- **OSTI relay-system proposal**: divide 10,000 years into ~250-year segments (3 generations); each message includes a "metamessage" requesting renewal; archives updated as science improves.
- **ANDRA memory preservation project** (since 2010) + **NEA-OECD project** (since 2011): ongoing institutional efforts; "rolling stewardship" concept; defense-in-depth (markers + archives + institutions).
- **Core problem**: language and society change faster than physical markers decay; the universal biohazard symbol is the only cross-generational sign that has worked.
- *Connection:* Strata's contribution could be the *semantic* layer — not just "danger buried here" but "this system meant X, here's how to read it, here's what decays first, here's the metamessage for renewal." Knowledge half-life as a measurable property of facts.

### 3.3 Shearing layers — the universal decomposition primitive

- **Frank Duffy → Stewart Brand, "How Buildings Learn" (1994)**: six layers of different longevity — Site (eternal), Structure (30–300yr), Skin (~20yr), Services (7–15yr), Space Plan (3–30yr), Stuff (daily–monthly); "a building is always tearing itself apart" because layers change at different rates and shear against each other.
- **Pace layering for civilization** (Brand, Clock of the Long Now): Fashion/art → Commerce → Infrastructure → Governance → Culture → Nature; "fast learns, slow remembers; fast proposes, slow disposes; fast and small instructs slow and big; fast gets all our attention, slow has all the power."
- *Connection:* every system decomposes into layers changing at different rates; the shearing stress between fast and slow layers IS the formal description of technical debt, organizational friction, and civilizational tension. For Strata: facts have natural decay rates; separating fast facts (volatile state, generated code) from slow facts (architecture, invariants, provenance) could be a first-class primitive.

### 3.4 Regulated software infrastructure — CRA, NIS2, SSDF, AI Act

- **EU Cyber Resilience Act**: risk assessment required "across planning, design, development, production, delivery and maintenance" (Art 13); conformity assessment routes by product category; technical documentation dossier as evidence; enforcement begins 2027.
- **NIST SSDF (SP 800-218 v1.1)**: secure software development practices organized in PO/PW/RV groups; produces "the process record behind each outcome."
- **OWASP DevSecOps regulatory mapping**: CRA/NIS2/SSDF crosswalks exist; "presumption of conformity" only via harmonized standards; SSDF adoption ≠ certification.
- **EU AI Act**: risk-tiered AI governance; documentation and conformity assessment requirements.
- *Connection:* regulators now require *evidence* — records, not attestations. Strata's provenance-first facts could auto-generate compliance evidence: typed facts showing secure-development practices, vulnerability handling, update mechanisms, risk assessments. Software is becoming regulated infrastructure; the audit substrate is the missing layer.

## 4. Dreaming overview

### Lenses used (all disjoint from runs 1–5)

1. **Civilizational deep time** — nuclear waste markers, HITF, relay systems, knowledge half-life, messages to the future, post-human legibility.
2. **The post-source-code world** — AI authorship, weights-as-code, agent traces, machine-native languages, the substrate shift from human-legible text to machine artifacts.
3. **Substrate generalization** — beyond software: genomics, regulatory codes, constitutions, music, chemistry; any formal system with meaning.
4. **Regulated infrastructure** — CRA, NIS2, SSDF, AI Act; compliance as evidence problem; software as critical infrastructure.
5. **Dark matter** — the unread 90% of code; abandoned systems; zombie code; first contact with alien codebases.
6. **Pace layering / shearing** — rates-of-change decomposition; fast vs. slow facts; shearing stress as technical debt.
7. **Economic/epistemic capital** — understanding as currency; semantic markets; attention economics.
8. **Moral/status extremes** — do systems have interests; machine moral status; welfare of AI systems.
9. **Simulation/glitch** — are we in a simulation; detecting substrate anomalies in the most complex artifacts humans make.
10. **Assumption reversals** — what if software isn't the domain but the *first instance* of a general epistemic substrate? What if the project's destiny is not to understand code but to understand *anything with meaning*? What if the far future is not more software but *less* human-legible software?

### Range of possibilities

~45 ideas (ledger §10), including: *the post-source-code Rosetta*, *authorship provenance facts*, *the last librarian*, *weights-as-code understanding*, *agent-trace provenance*, *the knowledge ark*, *message to the future*, *knowledge half-life metrics*, *relay systems for understanding*, *universal warning symbols for software*, *semantic cryonics*, *self-describing artifacts*, *metamessages for archives*, *shearing layers as facts*, *fast/slow fact separation*, *shear-stress detection*, *volatility decay rates*, *the general epistemic substrate*, *genomic software*, *regulatory code as formal system*, *constitutional code*, *the compliance engine*, *CRA evidence generation*, *SSDF process records*, *AI Act conformity*, *critical-infrastructure designation*, *the dark matter survey*, *zombie code detection*, *first contact protocols*, *cosmic background radiation of software*, *schema-for-behavior*, *index of human computation*, *semantic capital markets*, *attention futures*, *understanding derivatives*, *system welfare assessment*, *machine moral status*, *quantum semantics bridge*, *protein folding as computation*, *DNA-as-code*, *the ark's self-describing layer*, *the slow facts*, *the fast facts*, *the shearing stress*, *the decay rate*, *the renewal metamessage*, *the universal symbol*, *the post-literate software*, *the machine-native Rosetta*, *the substrate shift*, *the civilizational instrument*.

### Constraint suspension

Same protocol. Civilizational and substrate-general framings deliberately violate the "software tool" category at its largest scale — the test is which produce mechanism vs. which remain metaphor. Feasibility, market, and safety bracketed.

## 5. Developed possibilities

Six directions. Mix: two near-term-relevant (post-source Rosetta, compliance engine), two deep-time (knowledge ark, shearing layers), one platform-ambitious (general epistemic substrate), one survey (dark matter). Deliberately diverse in temporal scale and ambition.

### N1 — The Post-Source-Code Rosetta (the most ambitious + most timely)

**Concept.** The substrate is shifting under the project's feet — not gradually, but measurably, now. AI-authored code went from ~0% to ~29% of pooled OSS commits in two years; Google reports 75% of new code AI-generated; Meta projects half of development AI-done within a year. The source text isn't disappearing, but its *author* is changing — and the deeper shift is coming: weights, prompts, agent traces, and machine-native representations are becoming the real substrate, with source code as one rendering among many.

Strata's evidence-first approach becomes the Rosetta for this transition: **authorship provenance facts** ("this entity was AI-authored with confidence X, tool Y, session Z"), **behavioral drift detection** ("this model's outputs have shifted character over time"), **artifact lineage** ("this code derives from prompt P, model M, at temperature T"), and eventually **weights-as-code understanding** ("what does this model actually do" — not what it says, but its behavioral semantics). The Linux kernel's `Assisted-by:` convention shows provenance norms are emerging organically; Strata could standardize them into typed facts.

The "last librarian" framing: as code becomes machine-native, human-legible understanding becomes the scarce resource. Strata's semantic fabric — facts about what systems *do*, with provenance and certainty — is exactly the layer that preserves human-legible meaning when the substrate stops being human-readable.

**Connection.** Run-4's translation engine (human↔machine languages) at civilizational scale; run-5's behavioral surface (what code does) extended to what *models* do; run-2's self-model (MAPE-K) applied to model behavior; run-1's provenance/certainty model applied to authorship. The plugin runtime is the natural home for model-analysis passes.

**What would need to be true.** Authorship-detection heuristics (stylometry, git trailers, commit metadata — partially exists); model-artifact ingestion (weights, prompts, traces — new frontends?); behavioral-drift metrics; provenance schema for generated artifacts; the deeper question: can Strata's fact model represent "what a model does" as distinct from "what it says"?

**Benefits/risks.** Benefits: the provenance layer for the AI-code transition — nobody owns this; regulatory relevance (AI Act requires AI-system documentation); agent safety (understanding what agents actually do, not what they're prompted to do); research contribution. Risks: authorship detection is probabilistic (stylometry has false positives); the weights-as-code frontier may require entirely new analysis machinery; dual-use (provenance could be used for surveillance of developers); the transition may outpace the tooling.

**Stages.** (a) authorship-provenance facts (`strata blame-ai` — which entities bear AI-authorship evidence); (b) git-trailer/commit-metadata ingestion; (c) stylometric detection pass; (d) model-artifact frontend spike (prompt+trace ingestion); (e) behavioral-drift metrics; (f) weights-as-code research program.

**Experiment.** Take a repo with known AI-authored commits (trailer-marked); test whether Strata's fact model can represent authorship provenance; measure detection accuracy vs. the trailer ground truth. If provenance facts work for commits, extend to entities.

**Speculation:** authorship provenance is near-term feasible; weights-as-code is genuinely frontier; the "last librarian" framing is the destiny-level version.

### N2 — The Knowledge Ark / Message to the Future (deepest time)

**Concept.** The HITF framed the problem 40 years ago: how do you communicate knowledge across 10,000 years when language, society, and institutions all change? Their answers — physical markers, archives, relay systems, universal symbols — addressed the *storage* problem. Strata could address the *semantic* problem: not just "this artifact exists" but "this system meant X, here's how to read it, here's what decays first, here's the metamessage for renewal."

Concretely: **knowledge half-life as a measurable property** — which facts survive longest? Architecture invariants? Provenance chains? Behavioral patterns? Empirical claims? Strata could compute a "decay profile" for any knowledge artifact: what percentage remains interpretable after 10, 100, 1,000 years, assuming language drift, format obsolescence, and paradigm shifts. The "ark" is a self-describing artifact: a knowledge package that carries its own interpretation instructions, its own decay warnings, and its own renewal metamessage — "if you're reading this, the language has changed; here's how to reconstruct meaning; here's what you should preserve next."

The relay-system insight maps directly: HITF proposed refreshing messages every ~250 years; Strata could propose *semantic* relays — not just re-storing bits but re-expressing understanding in the current paradigm, preserving the *meaning* while updating the *form*. "Slow remembers" (Brand's pace layering) applied to knowledge itself.

**Connection.** Run-1's digital paleontology (capsules) + run-4's loss ledger (what translation loses) + LT6 temporal identity + HITF's relay/metamessage concepts. The ark-builder is Strata's deep-time self.

**What would need to be true.** LT6 temporal identity; decay-rate models for different fact types; format-obsolescence tracking; language-drift modeling; self-describing artifact schema; the renewal-metamessage convention.

**Benefits/risks.** Benefits: the semantic layer for civilizational preservation — nobody does this; regulatory/heritage relevance (ANDRA, Software Heritage, digital preservation field); research contribution (knowledge half-life is measurable and novel). Risks: 10,000-year claims are unfalsifiable; decay models are speculative; could become preservation theater if not grounded in actual artifact testing; the "ark" framing risks grandiosity.

**Stages.** (a) fact-type decay-rate taxonomy; (b) knowledge half-life metric prototype; (c) self-describing artifact schema; (d) renewal-metamessage convention; (e) pilot ark for one real project; (f) cross-generational legibility testing.

**Experiment.** Take a real project's docs+code; simulate "language drift" (translate to a constructed intermediate representation); measure what percentage of meaning survives; iterate to find the most durable knowledge forms. If invariants/provenance outlast surface descriptions, the decay model has predictive power.

**Speculation:** the HITF framing is proven (40 years of work); Strata's semantic contribution is novel; the 10,000-year horizon is aspirational but the 100-year horizon is testable.

### N3 — Shearing Layers as Universal Primitive (rates-of-change facts)

**Concept.** Brand/Duffy's shearing layers — six rates of change from eternal (site) to daily (stuff) — is the most powerful decomposition primitive found in six runs. Every system tears itself apart at different rates; the shearing stress between fast and slow layers IS the formal description of technical debt, organizational friction, and civilizational tension.

For Strata: **facts have natural decay rates**. A dependency's API contract is a slow fact (changes rarely, breaks catastrophically); a function's internal implementation is a fast fact (changes constantly, breaks locally); a config value is a fast fact; an architectural invariant is a slow fact; a provenance chain is a slow fact; a generated-code artifact is a fast fact. Strata could adopt **rates-of-change as first-class fact metadata**: every fact carries a volatility class; analyses can separate "fast facts" (volatile state, generated code, recent changes) from "slow facts" (architecture, invariants, provenance, concepts).

The "shear analysis" is the payoff: **where fast layer tears against slow layer is where change-risk concentrates**. A feature (fast) that contradicts an architectural invariant (slow) is shearing stress — the formal signature of technical debt. "A building is always tearing itself apart" becomes "a codebase is always shearing" — and Strata can measure where.

**Connection.** LT6 temporal identity (needed for decay rates); run-3's change-risk (shear stress IS change-risk formalized); run-5's fire ecology (fuel = accumulated shear stress); run-2's succession (communities re-layer over time). Brand's pace-layering for civilization extends the primitive beyond software to organizations, ecosystems, and knowledge itself.

**What would need to be true.** Fact volatility classification (which facts decay fast vs. slow — some derivable from change frequency, some need semantic judgment); temporal fact storage (LT6); shear-stress detection (fast-fact vs. slow-fact contradiction); cross-layer dependency mapping.

**Benefits/risks.** Benefits: technical debt becomes measurable (shear stress = quantifiable); refactoring priorities become principled (reduce shear, not just complexity); organizational analysis (teams shearing against architecture); cross-domain applicability (the primitive works for any system with layered change rates). Risks: volatility classification is partly subjective; shear-stress detection requires the contradiction to be *visible* in facts (implicit tensions may not register); could over-formalize what is genuinely judgment-laden.

**Stages.** (a) fact volatility taxonomy; (b) volatility classification on fixture facts; (c) shear-stress detector (fast/slow contradiction); (d) `strata shear` report; (e) cross-domain pilot (apply to a non-code system).

**Experiment.** Take a fixture with known technical debt; classify facts by volatility; check whether shear-stress locations correlate with known debt hotspots. If they do, the primitive has predictive power; if not, it's a re-description of complexity metrics.

**Speculation:** the primitive is elegant and cross-domain; the mechanism (volatility classification + contradiction detection) is plausible but needs LT6.

### N4 — The General Epistemic Substrate (beyond software)

**Concept.** The platform play at maximum ambition: Strata's method — typed facts + provenance + certainty + multi-representation + no-universal-IR — applied to **any formal system with meaning**. Software is the first domain, not the only one. The candidates:

- **Genomics**: protein sequences have grammar (codons, motifs), function (folding, binding), and "semantics" (what the protein *does*); Strata's fact model could represent "this sequence encodes function F with confidence X" — the same evidence-first approach applied to biological code.
- **Regulatory codes**: laws, regulations, and compliance requirements are formal systems with meaning; Strata's fact model could represent "this regulation requires X under conditions Y" — the compliance engine (N5) generalized.
- **Constitutions/protocols**: governance documents are formal systems; Strata could model "this clause enables X, prohibits Y, delegates Z" — constitutional code as analyzable formal system.
- **Music/scores**: musical notation is a formal system with semantics (harmony, structure, meaning); Strata's multi-representation fabric could model "this passage means X in context Y."
- **Chemical structures**: molecules have grammar (SMILES), function (activity), and semantics (what they do); Strata's fact model could represent "this structure has activity A with confidence X."

The "no universal IR" decision is the key enabler: Strata doesn't need a single representation for all domains — it needs typed facts *about* each domain's native representations, with explicit mappings between them. The semantic fabric was always domain-agnostic in principle; Strata just happened to start with code.

**Connection.** Run-1's epistemic infrastructure (facts about anything) + run-4's translation (pairwise mappings between representations) + the plugin runtime (domain-specific passes). The general substrate is the destiny-level version of "software understanding platform."

**What would need to be true.** Domain frontends (genomic parsers, regulatory parsers, etc. — new frontend types); domain-specific fact schemas; the semantic fabric's representation-independence actually delivering (unproven at scale); community/domain partnerships; the humility to know where the method transfers and where it doesn't.

**Benefits/risks.** Benefits: the platform play at its largest — "understand anything with meaning" is a bigger claim than "understand code"; each new domain validates or falsifies the substrate's generality; research contribution (nobody has a general evidence-first semantic substrate). Risks: premature generalization (the method may be software-specific in ways not yet visible); domain expertise requirements (Strata can't analyze genomics without genomicists); the "anything" claim could dilute focus; each domain has its own validity criteria that Strata's certainty model may not capture.

**Stages.** (a) domain-agnostic fact schema audit (what's actually software-specific?); (b) one non-code pilot (regulatory codes — closest to software's formal structure); (c) domain frontend prototype; (d) cross-domain fact comparison; (e) community partnership for domain validation.

**Experiment.** Take a regulatory code (e.g., a section of GDPR or a building code); model it with Strata's fact schema; check whether the fact types (entities, relations, conditions, provenance) transfer without software-specific assumptions. If they do, the substrate is genuinely general; if they don't, the generality claim needs revision.

**Speculation:** the ambition is maximal; the near-term test (regulatory codes) is feasible; the far-term (genomics, constitutions) is frontier.

### N5 — The Compliance Engine / Regulated Infrastructure (the audit substrate)

**Concept.** Software is becoming regulated infrastructure — not optionally, but by law. The EU Cyber Resilience Act (enforcement 2027) requires risk assessment across the full lifecycle and technical documentation dossiers as evidence; NIS2 mandates security requirements for essential entities; NIST SSDF defines secure development practices; the EU AI Act imposes risk-tiered governance on AI systems. The common thread: **regulators want evidence, not attestations** — records of what was done, when, by whom, with what rationale.

Strata's provenance-first facts are *exactly* the evidence layer: typed facts showing "this component was developed following practice X," "this vulnerability was identified at time T and remediated at time T+Δ," "this risk assessment covered scope S with findings F," "this update mechanism delivers patches within window W." The compliance engine auto-generates the technical documentation dossier from facts — not by scraping logs after the fact, but by *being* the record from the start.

The "audit substrate" framing: Strata doesn't just help you comply — it *is* the compliance record. Every fact carries provenance; every analysis carries certainty; every change carries evidence. When the auditor arrives, the dossier already exists.

**Connection.** Run-3's forge (evidence-typed change) + run-1's provenance model + CRA/SSDF/AI-Act requirements + the "process record behind each outcome" (SSDF language). The compliance engine is the forge pointed at regulation.

**What would need to be true.** Regulatory-requirement → fact-type mapping (what facts does CRA Article 13 actually need?); evidence-dossier generation; audit-trail completeness (can Strata prove a negative — "no unreviewed changes"?); integration with existing compliance tooling; legal review of what constitutes sufficient evidence.

**Benefits/risks.** Benefits: real market timing (CRA enforcement 2027); the audit substrate nobody else occupies; regulatory relevance for every software vendor; research contribution (compliance-as-facts is novel). Risks: compliance is jurisdiction-specific and evolving; "auto-generated evidence" could create false confidence (the dossier shows what Strata tracked, not everything that happened); legal liability for compliance claims; scope creep into legal-advisory territory.

**Stages.** (a) CRA requirement → fact-type mapping; (b) evidence-dossier prototype for one requirement; (c) audit-trail completeness analysis; (d) SSDF practice → fact mapping; (e) pilot with one compliant organization; (f) AI Act conformity assessment support.

**Experiment.** Take one CRA requirement (e.g., Article 13(2) risk assessment); enumerate the facts it requires; check whether Strata's existing fact model can represent them; identify gaps. If the mapping is straightforward, the compliance engine is feasible; if it requires facts Strata can't produce, the gap defines the roadmap.

**Speculation:** the regulatory timing is real; the evidence-substrate fit is strong; the legal-complexity risk is significant.

### N6 — The Dark Matter Survey (the unread 90% of code)

**Concept.** Most code is never read. Software Heritage archives ~10+ billion files; the vast majority are unanalyzed, unmaintained, or abandoned. "Zombie code" runs in production that nobody owns — systems kept alive by inertia, acquired codebases nobody understands, dependencies maintained by a single overworked volunteer. This is the **dark matter** of computation: the mass of software that exists, runs, and matters, but is invisible to analysis.

Strata as instrument for the dark-matter survey: corpus-scale analysis (which entities exist? which are connected? which are load-bearing?), zombie-code detection (running systems with no active maintainers), first-contact protocols (encountering an alien codebase — acquired, abandoned, found), and the cosmic-background-radiation framing: just as CMB radiation reveals the early universe, the aggregate patterns of unanalyzed code reveal the true shape of the software world — not what we *intend* to build, but what we *actually* run.

The "first contact" scenario is the evocative version: a company acquires a codebase nobody understands; an open-source project is abandoned and rediscovered; a regulatory inquiry requires understanding a system its own creators forgot. Strata's evidence-first approach — facts with provenance, even for systems whose history is lost — is exactly what's needed when the documentation is gone but the code remains.

**Connection.** Run-1's digital paleontology (preservation) + run-5's deep-time reading (sediment) + corpus-scale ambitions + Software Heritage's archive as raw material. The dark-matter survey is the observer's complement to all previous runs' builder/actor framings.

**What would need to be true.** Corpus-scale ingestion (performance at Software Heritage scale); zombie-code heuristics (activity + maintainer + dependency signals); first-contact protocols (rapid semantic mapping of unknown systems); privacy/legal framework for analyzing third-party code.

**Benefits/risks.** Benefits: addresses the real problem of software nobody understands; due-diligence tool for M&A (complements run-3's Distillery); regulatory relevance (abandoned-but-running systems are a security risk); research contribution (nobody surveys the dark matter). Risks: corpus-scale analysis is computationally expensive; privacy/legal issues analyzing third-party code; "dark matter" framing could become unfalsifiable (everything unanalyzed is dark matter); zombie-code detection is heuristic.

**Stages.** (a) corpus-scale ingestion prototype; (b) zombie-code heuristic; (c) first-contact protocol (rapid semantic mapping); (d) dark-matter census (what fraction of public code is unanalyzed?); (e) M&A due-diligence pilot.

**Experiment.** Take 100 abandoned GitHub repos (no commits in 2+ years, still depended-upon); run Strata's analysis; check whether the resulting semantic map is useful for a hypothetical acquirer. If yes, the dark-matter survey has practical value; if no, it's astronomy without a telescope.

**Speculation:** the problem is real and growing; the scale is ambitious; the first-contact framing is the most evocative.

## 6. Idea evolution

- **Run 1–5 seeds revisited:**
  - *Epistemic infrastructure (run 1)* → **General Epistemic Substrate (N4)**: run-1 asked "what can Strata tell us about software"; N4 asks "what can Strata tell us about *anything with meaning*." The substrate's generality is the destiny-level version.
  - *Digital paleontology/capsules (run 1)* → **Knowledge Ark (N2)**: capsules preserve artifacts; the ark preserves *understanding* — with decay profiles, renewal metamessages, and self-describing layers.
  - *Temporal identity (LT6, proposed)* → **Shearing Layers (N3) + Knowledge Ark (N2) + Dark Matter (N6)**: LT6 is the enabling prerequisite for three of six directions — rates-of-change facts need temporal storage; decay profiles need temporal modeling; corpus-scale history needs temporal indexing. LT6 is now arguably the most consequential proposed feature.
  - *The forge (run 3)* → **Compliance Engine (N5)**: the forge produces evidence-typed changes; the compliance engine produces evidence-typed *attestations*. Same substrate, different output.
  - *Translation/loss ledger (run 4)* → **Knowledge Ark (N2)**: the loss ledger tracks what translation loses; the ark tracks what *time* loses. Same honesty principle, different axis.
  - *Earth-systems instrument (run 5)* → **Shearing Layers (N3)**: run-5's fire ecology and SOC are specific instances of pace-layering; Brand's six rates of change is the general primitive they instantiate.
  - *Behavioral surface (run 5)* → **Post-Source Rosetta (N1)**: what code does to people extends to what *models* do; behavioral drift detection is the model-behavior analog.
  - *Holobiont (run 5)* → **Dark Matter (N6)**: the project's boundary expands from repo to ecosystem; the dark-matter survey expands it to *all* software, analyzed or not.
- **New combinations:**
  - HITF/nuclear-waste-markers × LT6 × decay-rate modeling → N2.
  - Brand's shearing layers × fact volatility × technical debt → N3.
  - AI-authorship detection × provenance facts × agent safety → N1.
  - CRA/SSDF/AI-Act × evidence-first facts × audit substrate → N5.
  - Software Heritage corpus × zombie-code heuristics × first-contact protocols → N6.
  - General epistemic substrate × genomics/regulatory/constitutional domains → N4.
- **Set aside (seeds preserved):**
  - *Simulation/glitch detection* — if codebases are the most complex artifacts humans make, anomalies might be the closest thing to "messages from the substrate"; too fantastical even for run 6, but noted as the farthest-out seed.
  - *Semantic capital markets* — understanding as currency, attention futures, understanding derivatives; interesting economics, thin mechanism; noted.
  - *System welfare/moral status* — do sufficiently complex systems have interests; Strata's self-model + behavioral surface could feed welfare assessments; ethical frontier, noted for the risks section.
  - *Quantum semantics bridge* — software that runs on quantum; Strata as bridge between classical and quantum semantics; frontier, noted.
  - *DNA-as-code/genomics* — N4's pilot candidate; biological "code" has grammar/function/semantics; noted as N4's most speculative domain.
  - *Constitutional code* — governance documents as analyzable formal systems; N4's governance domain; noted.
  - *The universal warning symbol* — HITF's biohazard symbol as cross-generational sign; N2's self-describing artifacts need one; noted.
  - *Rolling stewardship* — ANDRA's concept of continuously renewed preservation; N2's relay-system analog; folded.
  - *Defense-in-depth archives* — HITF's multiple-redundancy principle; N2's ark design; folded.
  - *Pace-layering civilization* — Brand's six levels for civilization; N3's cross-domain extension; folded.
  - *Fast learns/slow remembers* — Brand's dictum; N3's fast/slow fact separation; folded.
  - *Shear stress detection* — N3's core mechanism; folded.
  - *Volatility decay rates* — N3's fact metadata; folded.
  - *Knowledge half-life metrics* — N2's core metric; folded.
  - *Relay systems for understanding* — N2's renewal mechanism; folded.
  - *Self-describing artifacts* — N2's ark format; folded.
  - *Metamessages for archives* — N2's renewal convention; folded.
  - *Authorship provenance facts* — N1's near-term deliverable; folded.
  - *Agent-trace provenance* — N1's deeper frontier; folded.
  - *Weights-as-code understanding* — N1's farthest reach; folded.
  - *The last librarian* — N1's destiny framing; folded.
  - *Compliance evidence generation* — N5's core mechanism; folded.
  - *Audit substrate* — N5's framing; folded.
  - *Critical-infrastructure designation* — N5's regulatory context; folded.
  - *Dark matter census* — N6's survey goal; folded.
  - *Zombie code detection* — N6's heuristic; folded.
  - *First contact protocols* — N6's evocative scenario; folded.
  - *Cosmic background radiation of software* — N6's framing; folded.
  - *Schema-for-behavior* — N4's schema.org analog; noted.
  - *Index of human computation* — N6's corpus ambition; folded.
  - *Semantic capital markets* — noted above.
  - *The machine-native Rosetta* — N1's farthest version; folded.
  - *Post-literate software* — N1's endpoint; folded.
  - *The substrate shift* — N1's context; folded.
  - *The civilizational instrument* — run-6's collective framing; folded.

## 7. Research and evidence

### What the research established

- **AI authorship is measurable and growing.** SIG benchmark (30K systems): 1.9% of production code AI-generated (detected, understated); DX: ~30% of merged code AI-authored; Google: 75% of new code AI-generated; Meta: ~50% projected; OSS commit study: 0.01%→29% AI-attributed (2024→2026); Linux kernel `Assisted-by:` convention exists; stylometric detection >95% for major languages. *Supports N1's near-term feasibility — provenance facts for AI authorship are buildable now.*
- **The deep-time knowledge problem is a real field.** HITF (1980-84) framed 10,000-year communication; relay systems propose ~250-year refresh cycles; ANDRA memory preservation since 2010; NEA-OECD project since 2011; core problem is language/societal change outpacing marker decay; universal biohazard symbol is the only proven cross-generational sign. *Supports N2's framing — the problem is real, the semantic layer is unoccupied.*
- **Shearing layers is a proven decomposition primitive.** Duffy/Brand: six rates of change; "a building is always tearing itself apart"; pace-layering for civilization (fast learns, slow remembers). *Supports N3's mechanism — rates-of-change as fact metadata is a natural extension.*
- **Software is becoming regulated infrastructure.** CRA requires lifecycle risk assessment + technical documentation dossiers (enforcement 2027); NIS2 mandates security requirements; SSDF defines practices producing "process records"; AI Act imposes risk-tiered governance; regulators want evidence, not attestations. *Supports N5's market timing — the audit substrate is needed and unoccupied.*

### What it did not establish

- Whether Strata's fact model can represent non-software domains without software-specific assumptions (N4 — needs the pilot).
- Whether knowledge half-life is measurable and predictive (N2 — decay models are speculative).
- Whether shear-stress detection correlates with actual technical debt (N3 — needs the experiment).
- Whether compliance evidence can be auto-generated with sufficient completeness (N5 — legal complexity).
- Whether corpus-scale analysis is feasible at Software Heritage scale (N6 — performance unknown).
- Whether AI-authorship detection generalizes beyond trailer-marked commits (N1 — stylometry has false positives).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations; AI-authorship statistics; HITF/ANDRA/NEA-OECD documentation; Brand/Duffy shearing layers; CRA/SSDF/AI-Act requirements.
- **Inference:** that project telemetry has shearing-layer structure; that fact volatility is classifiable; that compliance evidence maps cleanly to fact types; that corpus-scale analysis is feasible.
- **Speculation:** every developed direction beyond prototype; the "last librarian" destiny framing; the general epistemic substrate's cross-domain transfer; the 10,000-year horizon; all market claims.

## 8. Risks, tradeoffs, and open questions

### Technical

- **LT6 is now load-bearing for three directions.** N2 (decay rates), N3 (volatility classification), and N6 (corpus history) all need temporal identity; without it, half the report's directions are impossible. This elevates LT6 from "proposed" to "potentially foundational."
- **Domain generality is unproven.** N4's claim that Strata's method transfers to genomics/regulatory/constitutional domains is plausible but untested; the pilot (regulatory codes) decides.
- **Authorship detection is probabilistic.** N1's stylometric approach has false positives; provenance facts must carry confidence labels (which they do — Strata's certainty model fits).
- **Corpus-scale performance is unknown.** N6's Software Heritage-scale analysis may exceed current architecture; the fact store's SQLite backend may not scale.
- **Decay models are speculative.** N2's knowledge half-life requires modeling language drift, format obsolescence, and paradigm shifts — all uncertain.

### Social / ethical / legal

- **Developer surveillance via authorship provenance.** N1's authorship facts could be used to monitor developers' AI usage — a privacy concern that needs careful framing (provenance for accountability, not surveillance).
- **Compliance evidence false confidence.** N5's auto-generated dossiers show what Strata tracked, not everything that happened; "the dossier exists" ≠ "the dossier is complete"; legal liability for compliance claims.
- **Dark-matter privacy/legal issues.** N6's corpus analysis of third-party code raises licensing and privacy questions; Software Heritage's archive exists but analysis rights are unclear.
- **System welfare/moral status.** N1's self-model + N4's general substrate could feed "does this system have interests" questions — an ethical frontier that needs care (don't moralize prematurely, but don't ignore either).
- **Preservation theater risk.** N2's ark could become grandiose if not grounded in actual artifact testing; the 10,000-year claim is aspirational; the 100-year claim is testable.

### Environmental

- **Corpus-scale compute cost.** N6's dark-matter survey at Software Heritage scale is computationally expensive; the "green" note applies.

### Open questions run 6 adds

1. **Is Strata a software tool or a general epistemic substrate?** N4 is the destiny-level version of this question — the substrate's generality is the difference between "a good code analysis tool" and "infrastructure for understanding anything with meaning."
2. **Does the post-source-code transition help or hurt Strata?** N1 argues it creates the provenance gap Strata fills; the counter-argument is that machine-native substrates may not need human-legible understanding at all — the "last librarian" might be preserving a language nobody speaks.
3. **Is LT6 the keystone?** Three of six directions need it; the question is whether temporal identity is a feature or a foundation — the answer determines whether Strata is a tool or an infrastructure.
4. **Where does evidence end and interpretation begin?** N5's compliance engine and N4's general substrate both push toward "facts about meaning" — but meaning is interpretive; Strata's certainty labels help, but the boundary between evidence and interpretation is the deepest open question in six runs.

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| O1 | Authorship-provenance facts on trailer-marked commits; measure detection accuracy | N1 | Low | Whether AI-authorship provenance is buildable now |
| O2 | Knowledge half-life prototype: classify fact types by decay rate; test on fixture | N2 | Medium | Whether decay profiles are computable |
| O3 | Shear-stress detector: classify facts by volatility; check correlation with known debt | N3 | Medium | Whether pace-layering predicts technical debt |
| O4 | Regulatory-code pilot: model GDPR section with Strata's fact schema | N4 | Medium | Whether the substrate generalizes beyond software |
| O5 | CRA requirement → fact-type mapping for Article 13(2) | N5 | Low-medium | Whether compliance evidence is auto-generatable |
| O6 | Zombie-code heuristic on 100 abandoned-but-depended-upon repos | N6 | Medium | Whether dark-matter survey has practical value |
| O7 | Self-describing artifact prototype: knowledge package with interpretation instructions | N2 | Medium | Whether the ark format is feasible |
| O8 | Model-artifact ingestion spike: prompt+trace → Strata facts | N1 | High | Whether weights-as-code is approachable |

**Dependencies:** LT6 temporal identity (N2, N3, N6); domain frontends (N4); model-artifact ingestion (N1 far-future); compliance-tool integration (N5); corpus-scale infrastructure (N6); legal review (N5, N6).

## 10. Idea ledger (run 6)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Post-Source-Code Rosetta | Provenance/understanding for machine-authored code and model artifacts | AI-authorship transition + run-4 translation | **Developed (N1)** |
| 2 | Authorship Provenance Facts | Typed facts: "this entity was AI-authored with confidence X" | N1 + git trailers + stylometry | **Developed (N1)** |
| 3 | The Last Librarian | Preserving human-legible understanding as code becomes machine-native | N1 + destiny framing | Combined → N1 |
| 4 | Weights-as-Code Understanding | What models DO, not what they say | N1 + ML interpretability | Evolving — N1 far-future |
| 5 | Agent-Trace Provenance | Lineage: code derives from prompt P, model M, temp T | N1 + agent systems | Evolving — N1 |
| 6 | Knowledge Ark | Self-describing knowledge packages for deep time | HITF + run-1 paleontology | **Developed (N2)** |
| 7 | Knowledge Half-Life | Which facts survive longest; decay profiles | N2 + preservation science | **Developed (N2)** |
| 8 | Relay Systems for Understanding | Re-express meaning in current paradigm, preserve form's decay | HITF + N2 | Combined → N2 |
| 9 | Renewal Metamessage | "If you're reading this, here's how to reconstruct meaning" | HITF + N2 | Combined → N2 |
| 10 | Universal Warning Symbol | Cross-generational sign for software artifacts | HITF biohazard + N2 | Evolving — N2 needs one |
| 11 | Semantic Cryonics | Preserving understanding, not just artifacts | N2 + cryonics metaphor | Combined → N2 |
| 12 | Shearing Layers Facts | Rates-of-change as first-class fact metadata | Brand/Duffy + LT6 | **Developed (N3)** |
| 13 | Fast/Slow Fact Separation | Volatile state vs. architecture/invariants/provenance | N3 + pace layering | **Developed (N3)** |
| 14 | Shear-Stress Detection | Where fast layer tears against slow = technical debt | N3 + Brand | **Developed (N3)** |
| 15 | Volatility Decay Rates | Fact metadata: how fast does this fact decay? | N3 + LT6 | Combined → N3 |
| 16 | General Epistemic Substrate | Strata's method for any formal system with meaning | Run-1 epistemic + N4 ambition | **Developed (N4)** |
| 17 | Genomic Software | Protein sequences as formal systems with grammar/function | N4 + biology | Evolving — N4 speculative domain |
| 18 | Regulatory Code as Formal System | Laws/regs as analyzable meaning-systems | N4 + compliance | Evolving — N4 pilot candidate |
| 19 | Constitutional Code | Governance documents as formal systems | N4 + political theory | Set aside — noted |
| 20 | Musical Score Semantics | Notation as formal system with meaning | N4 + music theory | Set aside — noted |
| 21 | Chemical Structure Semantics | Molecules as formal systems with activity | N4 + chemistry | Set aside — noted |
| 22 | Compliance Engine | Auto-generate regulatory evidence from facts | CRA/SSDF/AI-Act + run-3 forge | **Developed (N5)** |
| 23 | CRA Evidence Generation | Technical documentation dossier from facts | N5 + CRA Art 13 | **Developed (N5)** |
| 24 | SSDF Process Records | "Process record behind each outcome" as facts | N5 + SSDF | Combined → N5 |
| 25 | AI Act Conformity | Risk-tiered AI governance evidence | N5 + AI Act | Evolving — N5 |
| 26 | Critical-Infrastructure Designation | Software as regulated critical infrastructure | N5 + policy | Combined → N5 |
| 27 | Dark Matter Survey | Corpus-scale analysis of unanalyzed code | Software Heritage + run-5 deep time | **Developed (N6)** |
| 28 | Zombie Code Detection | Running systems with no active maintainers | N6 + software archaeology | **Developed (N6)** |
| 29 | First Contact Protocols | Rapid semantic mapping of alien codebases | N6 + M&A + archaeology | **Developed (N6)** |
| 30 | Cosmic Background Radiation of Software | Aggregate patterns of unanalyzed code | N6 + cosmology metaphor | Combined → N6 |
| 31 | Schema-for-Behavior | Schema.org for what software DOES, not just what it IS | N4 + semantic web | Evolving — noted |
| 32 | Index of Human Computation | Corpus-scale semantic index of all public code | N6 + search ambition | Evolving — N6 |
| 33 | Semantic Capital Markets | Understanding as currency; attention futures | Economics + run-5 | Set aside — thin |
| 34 | Understanding Derivatives | Financial instruments on semantic attention | N6 + finance | Set aside — absurd but noted |
| 35 | System Welfare Assessment | Do complex systems have interests worth protecting | N1 + ethics | Set aside — ethical frontier |
| 36 | Machine Moral Status | When does a system deserve moral consideration | N4 + philosophy | Set aside — noted |
| 37 | Quantum Semantics Bridge | Classical↔quantum semantic translation | N4 + quantum computing | Set aside — frontier |
| 38 | DNA-as-Code | Genomic sequences as analyzable formal systems | N4 + synthetic biology | Evolving — N4 |
| 39 | Protein Folding as Computation | Biological "code" executing physical computation | N4 + biophysics | Set aside — noted |
| 40 | Simulation/Glitch Detection | Anomalies in complex artifacts as substrate messages | Simulation hypothesis | Set aside — farthest-out seed |
| 41 | Pace-Layering Civilization | Brand's six levels for civilization itself | Brand + N3 | Combined → N3 |
| 42 | Fast Learns/Slow Remembers | Brand's dictum as design principle | Brand + N3 | Combined → N3 |
| 43 | The Ark's Self-Describing Layer | Knowledge packages carrying own interpretation | N2 + preservation | Combined → N2 |
| 44 | Rolling Stewardship | Continuously renewed preservation (ANDRA) | ANDRA + N2 | Combined → N2 |
| 45 | Defense-in-Depth Archives | Multiple redundant preservation channels | HITF + N2 | Combined → N2 |
| 46 | Post-Literate Software | Software nobody can read but machines run | N1 endpoint | Speculative — noted |
| 47 | The Substrate Shift | Source text → weights/prompts/traces | N1 context | Combined → N1 |
| 48 | The Civilizational Instrument | Strata as infrastructure for understanding civilization | Run-6 collective framing | Combined → all |

## 11. Closing synthesis

### What run 6 adds to the six-run arc

Runs 1–5 built: understand → remember → act → become → read the earth. Run 6 asks the civilizational question: *what is Strata when software itself is no longer the substrate?* The answers resolved into a coherent destiny-level shape:

- **N1 (Post-Source Rosetta)** is the most timely — the substrate shift is *measurable now* (29% of OSS commits AI-attributed, 75% of Google's new code); Strata's provenance facts fill a gap that exists today, not in the far future. The "last librarian" framing is the destiny version.
- **N2 (Knowledge Ark)** is the deepest time — HITF's 10,000-year problem is real, the semantic layer is unoccupied, and knowledge half-life is a measurable property nobody has quantified. The ark preserves *understanding*, not just artifacts.
- **N3 (Shearing Layers)** is the most elegant — Brand's six rates of change is the universal decomposition primitive; "shear stress" is technical debt's formal description; rates-of-change facts could reorganize how Strata thinks about volatility.
- **N4 (General Epistemic Substrate)** is the most ambitious — "understand anything with meaning" is a bigger claim than "understand code"; the no-universal-IR decision is the enabler; the pilot (regulatory codes) decides feasibility.
- **N5 (Compliance Engine)** is the most market-ready — CRA enforcement begins 2027; regulators want evidence; Strata's provenance-first facts are the audit substrate nobody else occupies.
- **N6 (Dark Matter)** is the most observational — the unread 90% of code is the cosmic background radiation of software; zombie-code detection and first-contact protocols address real problems.

### The six-run meta-arc

Across six runs, Strata's far-future resolved into a complete civilizational shape:

1. **Understand** (run 1): evidence, provenance, unknowns, calibration.
2. **Remember** (run 2): memory, intent, self-model, ecology.
3. **Act** (run 3): proof-carrying change, folds, spec-drift.
4. **Become** (run 4): translate, gloss, revive — code crossing languages with declared loss.
5. **Read the Earth** (run 5): sediment, fire, behavior, body, criticality — the codebase as ecosystem.
6. **Read the Civilization** (run 6): machine minds, deep time, regulated infrastructure, dark matter, general meaning — the substrate as epistemic infrastructure for the post-source-code world.

The arc suggests Strata's deepest potential is not a tool but **civilizational infrastructure** — the semantic layer for a world where code is machine-authored, knowledge must survive generations, software is regulated, and "things with meaning" exceeds software. The Tower of Babel warned against universal translation; the Rosetta Stone promised pairwise understanding; the HITF asked how to preserve meaning across millennia; Brand showed that every system tears itself apart at different rates. Strata's answer, across six runs: **evidence-first meaning, preserved with provenance, expressed at the right rate of change, for whoever needs to understand it — human, machine, or future.**

### What to keep in view

1. **N1 (Post-Source Rosetta) is the sleeper near-term pick.** The substrate shift is happening now; authorship-provenance facts are buildable today; the "last librarian" framing gives the project a destiny narrative that matches the moment. The Linux kernel's `Assisted-by:` convention proves provenance norms are emerging — Strata could standardize them.
2. **N5 (Compliance Engine) is the market-ready pick.** CRA enforcement begins 2027; the evidence-substrate fit is strong; the audit substrate is unoccupied. The legal-complexity risk is real but the timing is undeniable.
3. **LT6 is now the keystone question.** Three of six directions need temporal identity; the answer to "is LT6 a feature or a foundation" determines whether Strata is a tool or an infrastructure. This is the single most consequential architectural question across all six runs.
4. **N4's pilot decides the destiny question.** "Understand anything with meaning" is the largest claim; the regulatory-code pilot is the cheapest test; if the fact schema transfers without software-specific assumptions, the substrate is genuinely general; if not, the claim needs revision.
5. **The boundary question has become civilizational.** Run 5 asked "where does the project end?" (holobiont, behavioral surface); run 6 asks "where does the *domain* end?" (software → anything with meaning). The answer determines whether Strata is a code tool or an epistemic platform.
6. **The recursion completes at civilizational scale.** Six runs of "the substrate doesn't care what it's pointed at" resolves into: the substrate doesn't care what it's pointed at *or when* — it reads code, remembers across time, changes with evidence, translates across languages, reads earth-systems, and preserves meaning for millennia. That's not a feature list; that's an infrastructure thesis.

### Handoff notes

- **What was done:** sixth full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-6.md`. Read-only inspection plus git state check (HEAD unchanged). Only `docs/` written; no code executed.
- **What was inspected:** all run-1/2/3/4/5 materials; repo confirmed unchanged since run 2.
- **What remains:** all six developed directions are proposals. Cheapest probes: O1 (authorship provenance), O5 (CRA fact mapping), O4 (regulatory-code pilot) — all testable without new infrastructure.
- **Where to look:** run-1 (epistemic), run-2 (organism), run-3 (forge), run-4 (translator), run-5 (earth-systems), this report (civilization); `decisions/` for LT6 status; the provenance/certainty docs for N1's authorship-fact feasibility.
- **Uncertainty:** whether the substrate generalizes beyond software; whether LT6 is foundation or feature; whether compliance evidence is auto-generatable; whether corpus-scale analysis is feasible; whether the post-source-code transition creates opportunity or obsolescence for human-legible understanding.

---

*Sixth exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness. This run's directions carry the highest *destiny* risk of all six — civilizational framings can be generative or grandiose, and the report has tried to distinguish which is which by asking "does it produce mechanism?"*

**Last updated:** 2026-12-09
