# Project Dreaming Synthesis — Eight Exploratory Runs

**Date:** 2026-12-09  
**Status:** Synthesis of exploratory reports; **not a roadmap, decision record, or commitment**  
**Scope:** Integrates the eight `project-dreaming` reports into the planning documentation while preserving their evidence discipline.

## Purpose

The eight dreaming reports deliberately expanded Strata's possibility space beyond the current Phase 2 trajectory. This document is the canonical integration point: it summarizes what the runs collectively establish, separates reusable signals from speculation, maps the developed directions onto existing workstreams and contracts, and records the questions that should gate any future promotion.

The reports remain the detailed sources. This synthesis should be read first; the reports should be consulted before acting on any individual direction.

## Evidence discipline

The dreaming reports are exploratory. Their directions are labeled by depth of development, not by readiness or commitment. Quantitative claims inside them are **report-cited** unless independently checked. This synthesis spot-checked only the external claims that would materially affect prioritization or risk framing; everything else remains report-cited.

| Claim area | Spot-check result | Planning consequence |
|---|---|---|
| EU Cyber Resilience Act timing | Confirmed: Regulation (EU) 2024/2847 entered into force 2024-12-10; main obligations apply from 2027-12-11, with reporting obligations beginning 2026-09-11. | N5 is time-sensitive research, not evidence that Strata can already produce compliance dossiers. |
| NIST SSDF | Confirmed: NIST SP 800-218 exists; SP 800-218r1 initial public draft for v1.2 was published 2025-12-17. | Secure-development mapping is a plausible research direction; evidence requirements remain unsettled. |
| Effort-estimation evidence | Confirmed: a 2024 ACM Computing Surveys SLR found information-quality issues are a recurring theme in software effort estimation. | P1's premise is credible; Strata's ability to improve estimates is unproven. |
| Semantic merge conflicts | Confirmed: recent work treats semantic conflict detection as a real but hard static-analysis problem with modest precision/recall. | P3 should start with datasets and narrow facts, not promise general conflict detection. |
| AI-code review bottleneck | Confirmed: a longitudinal enterprise study reports rising PR volume, longer review queues, and AI-attributed PR merge-latency effects. | P4 is timely, but single-firm/proprietary evidence limits generalization. |
| Change-impact analysis accuracy | Confirmed: a JSS 2015 study reports dynamic CIA precision around 38–50% and recall around 50–56% for studied Java changes. | P2 should report coverage and uncertainty rather than claim completeness. |
| Test-suite rot | Confirmed: DrTest found rotten green tests; TEBench shows test-stale is the hardest evolution type; recent work reports fault-enforcing generated tests persisting. | S2 is grounded; a Strata probe should audit test intent, not just coverage. |
| Attention residue / interruption recovery | Confirmed: ready-to-resume planning reduces attention residue in experimental work. | S6 has a plausible mechanism; product value and privacy boundaries need validation. |
| Hidden coupling / silent semantic violations | Confirmed: OSDI'22 documents silent semantic violations in distributed systems; later work identifies cross-system interaction failures in cloud incidents. | S3/P6 point to a real failure class that static facts alone may not fully cover. |
| AI-authorship prevalence | Directional only: selected-repository studies report high pooled AI-attributed commit shares but much lower medians across projects; measurement is lower-bound and heterogeneous. | N1/O1 should start with provenance capture, not claims about true AI share. |

## Source inventory

| Run | Report | Lens | Primary contribution | Main caution |
|---|---|---|---|---|
| 1 | [Epistemic infrastructure](../reports/project-dreaming-far-future-2026-12-09.md) | Evidence, ignorance, variants, history | D1–D6: evidence brokers, coverage maps, variant reasoning, paleontology, semantic diffing, project vital signs | Strongest foundation, but several directions depend on contracts that are still planned |
| 2 | [Organism, memory, ecology](../reports/project-dreaming-far-future-2026-12-09-run-2.md) | Living systems and calibration | E1–E6: calibration, intent layer, stereoscopic semantics, freshness, epidemiology, self-health | Calibration and intent inference risk false precision and privacy creep |
| 3 | [Forge / write-capable Strata](../reports/project-dreaming-far-future-2026-12-09-run-3.md) | Change generation and verification | G1–G6: forge, origami folds, permaculture, spec drift, naming/IP, distillation | Breaks the read-only assumption; requires trust, sandboxing, and legal review |
| 4 | [Tower and Rosetta](../reports/project-dreaming-far-future-2026-12-09-run-4.md) | Translation and interoperability | I1–I6: subtitles, transcreation, back-translation, false friends, language nests, loss ledger | Translation quality and community/governance risks are large |
| 5 | [Earth-systems instrument](../reports/project-dreaming-far-future-2026-12-09-run-5.md) | Longitudinal, ecological, behavioral | L1–L6: sediment core, fire ecology, behavioral surface, proprioception, holobiont, sandpile | Metaphors are useful only when tied to measurable mechanism; privacy is a hard boundary |
| 6 | [Civilizational scale](../reports/project-dreaming-far-future-2026-12-09-run-6.md) | Post-source, deep time, substrate, regulation | N1–N6: post-source Rosetta, knowledge ark, shearing layers, general substrate, compliance, dark matter | Furthest horizon; many directions need external ecosystems and legal/governance models |
| 7 | [Unfulfillable wishes](../reports/project-dreaming-far-future-2026-12-09-run-7.md) | Measured developer pain | P1–P6: estimation, breakage surface, semantic merge, AI-code triage, runtime-informed semantics, unknown-unknowns | Best near-term corrective; still requires calibration and coverage honesty |
| 8 | [Latent developer pain](../reports/project-dreaming-far-future-2026-12-09-run-8.md) | Overlooked needs and cognitive burden | S1–S6: comprehension illusion, zombie tests, hidden coupling, workarounds, business rules, ready-to-resume | Highest inference/privacy risk; latent needs must be validated before building |

## What the eight runs collectively establish

1. **Strata's durable differentiator is epistemic infrastructure.** Evidence, provenance, certainty, coverage, and unknowns recur across every run. Directions that weaken those properties should be treated as suspect.
2. **LT6-style temporal identity is the load-bearing prerequisite.** Most longitudinal, diffing, ecology, translation, provenance, and pain-measurement directions assume a stable way to relate entities across revisions. It remains a planned capability, not an implemented foundation.
3. **M1/Q1 structured query and diagnostics contracts are the near-term unlock.** Agent-facing surfaces, coverage reports, decision-support exports, and most probes need machine-readable results with explicit unknowns.
4. **The runs form an arc, not eight disconnected ideas.** Runs 1–6 expand identity and horizon; runs 7–8 pull the same substrate back toward measured and latent developer value. The final corrective is important: far-future framings must survive mechanism and user-value tests.
5. **"Unknown is a result" is a product feature candidate.** Coverage, freshness, producer disagreement, unknown-unknown anomaly reports, and calibration should be first-class outputs rather than hidden gaps.
6. **Write-capable and agent-facing directions are strategic forks.** They may be valuable, but they change Strata from a read-only evidence platform into a change/planning/verification layer. That requires explicit decision records, trust tiers, and sandboxing.
7. **Privacy is a hard boundary for the most interesting latent directions.** Behavioral traces, cognitive-state inference, hosted agent memory, production telemetry, contributor metrics, and business-rule extraction all need consent, minimization, and clear non-goals.
8. **Metaphor is a search heuristic, not a requirement.** Sediment, fire, organism, Rosetta, ark, and sandpile framings are useful for generating probes; they become harmful if they substitute for measurable mechanism.

## Convergent clusters

| Cluster | Representative directions | Why it converges | Gate before promotion |
|---|---|---|---|
| Epistemic honesty and coverage | D2, E1, E4, E6, P2, P6, S2 | Nearly every run needs unknowns, freshness, calibration, and self-health to avoid false confidence | Coverage/diagnostics contracts and corpus baselines |
| Agent-facing evidence and decision support | D1, P1, P3, P4, S6 | Agents need structured evidence, not prose; developer pain is increasingly review/merge/estimation load | M1 structured APIs, provenance, privacy model |
| Change safety and verification | D5, G1, G2, G4, I2, I6, P2 | Understanding only pays off if it improves change confidence; write-capable variants raise the stakes | LT6 identity, change-plan contracts, sandbox/trust model |
| Longitudinal and ecological memory | D4, D6, E2, E5, L1, L2, N2, N3, S4 | Time, decay, contagion, and criticality require stable identity and history | LT6/LT13 temporal storage and evaluation corpus |
| Boundary, ecosystem, and compliance | G5, L3, L5, N4, N5, N6, S3, S5 | Cross-boundary semantics, supply chain, regulation, and hidden coupling share governance/privacy problems | LT8 ecosystem model, privacy, legal review |
| Translation, heritage, and distillation | I1–I6, G6, N1, N2 | Cross-language and cross-model meaning preservation needs explicit mappings and loss accounting | Semantic mappings, provenance, leakage tests |
| Latent and behavioral needs | L3, L4, P5, S1, S3, S5, S6 | The highest-value unarticulated needs are also the easiest to over-infer | User research, consent, minimality, non-surveillance policy |

## Canonical direction catalog

Status meanings: **Proposed** = grounded enough for a bounded probe once prerequisites exist; **Speculative** = far-future or needs strong validation; **Research needed** = user/external evidence should precede technical work. None of these are commitments.

| ID | Direction | Cluster | Status | Cheapest probe | Hard dependency / main risk |
|---|---|---|---|---|---|
| D1 | Evidence Broker | Agent-facing evidence | Proposed | Agent A/B: raw facts vs. evidence envelopes | M1 structured APIs; hosted privacy model |
| D2 | Map of Ignorance | Epistemic honesty | Proposed | Coverage report over one repo | Fact coverage metadata; diagnostics contract |
| D3 | Multiverse Configurations | Longitudinal/variants | Proposed | Variant differential report | Variant semantics; LT6 for cross-variant identity |
| D4 | Digital Paleontology | Longitudinal memory | Speculative | Capsule round-trip test | LT6/LT13; export schema; privacy |
| D5 | Semantic Referee | Change safety | Proposed | Evidence-backed diff report | LT4/LT6; equivalence claims need narrow scope |
| D6 | Vital Signs | Longitudinal/ecology | Speculative | Single-project longitudinal metrics report | LT13; benchmark corpus; metric validity |
| E1 | Epistemic Calibration | Epistemic honesty | Proposed | Producer agreement/disagreement report | Multiple producers; calibration labels |
| E2 | Intent Layer | Longitudinal memory | Research needed | Developer interviews + fact-family sketch | Privacy; demand evidence; LT6 |
| E3 | Stereoscopic Semantics | Epistemic honesty | Speculative | Producer disagreement as evidence | Multiple independent producers |
| E4 | Stigmergic Freshness | Epistemic honesty | Proposed | Freshness/decay terrain report | Timestamp semantics; LT13 for longitudinal view |
| E5 | Dependency Epidemiology | Longitudinal/ecology | Speculative | Change blast-radius pilot | Blast-radius validation; LT6/LT8 |
| E6 | MAPE-K Self-Health | Epistemic honesty | Proposed | Analyzer self-health report | Pass registry/telemetry; metric honesty |
| G1 | Forge | Change safety | Speculative | Evidence-typed change plan prototype | LT6; trust tiers; sandbox; human approval |
| G2 | Origami Proof | Change safety | Proposed | Narrow fold schema + rename refactor | LT4 semantic diff; fold catalog risk |
| G3 | Permaculture Zones | Change safety | Proposed | Zone metadata + analysis-profile sketch | Analysis profiles; metaphor-to-mechanism mapping |
| G4 | Spec-Anchored Drift | Change safety | Proposed | Spec-claim facts + drift report | Spec artifacts; LT6; provenance for claims |
| G5 | Appellation Engine | Boundary/IP | Speculative | Naming/IP report prototype | Legal review; provenance; license policy |
| G6 | Distillery | Translation/heritage | Speculative | Distillate leakage test | Entity export; privacy; leakage metric |
| I1 | Semantic Subtitles | Translation | Proposed | Dual-track annotated output | Semantic model; mapping records |
| I2 | Transcreation | Translation/change | Speculative | Loss-budgeted refactor prototype | LT5/LT6; safety evidence; human review |
| I3 | Back-Translation QA | Translation | Research needed | Round-trip drift report | Translation metric validation; user study |
| I4 | False Friends | Translation | Proposed | Cross-language false-friend probe | Concept/file curation; language pairs |
| I5 | Language Nests | Translation/community | Speculative | Community/governance research | External communities; trust model |
| I6 | Loss Ledger | Translation | Proposed | Loss-budget schema + report | Mappings; provenance; metric calibration |
| L1 | Sediment Core | Longitudinal/ecology | Speculative | Concept-archaeology pilot | LT6; Git/CI history; evaluation corpus |
| L2 | Fire Ecology | Longitudinal/ecology | Speculative | Burn-severity metric prototype | Change-risk evidence; metric validation |
| L3 | Behavioral Surface | Latent/behavioral | Research needed | Dark-pattern/behavioral surface research | Privacy; behavioral facts; legal/ethical review |
| L4 | Proprioception | Latent/UX | Speculative | Blind-spot report prototype | Graph/UX; metric validation; user study |
| L5 | Holobiont | Boundary/ecosystem | Speculative | Keystone-dependency report | LT8; dependency evidence; metric validation |
| L6 | Sandpile | Longitudinal/ecology | Speculative | Power-law/criticality report | LT6/LT13; incident data; statistical care |
| N1 | Post-Source Rosetta | Translation/provenance | Proposed | AI-authorship provenance capture | Provenance model; authorship signals; privacy |
| N2 | Knowledge Ark | Longitudinal/heritage | Speculative | Capsule format prototype | LT6/LT13; export schema; long-term storage |
| N3 | Shearing Layers | Longitudinal/ecology | Proposed | Volatility taxonomy report | LT6; layer boundaries; taxonomy validation |
| N4 | General Substrate | Boundary/substrate | Research needed | Non-code domain pilot | Domain frontends; fact schema; user research |
| N5 | Compliance Engine | Boundary/compliance | Proposed | CRA/SSDF evidence mapping | LT8; provenance; audit schema; legal review |
| N6 | Dark Matter | Boundary/ecosystem | Speculative | Corpus-scale unknown/incident pilot | Corpus infrastructure; privacy; anomaly validation |
| P1 | Effort Estimation | Agent-facing/decision | Research needed | Estimate with coverage/confidence intervals | LT6/history; calibration data; user validation |
| P2 | Breakage Surface | Epistemic/change | Proposed | Coverage + invariant + test-intent report | Coverage semantics; invariants; test-intent facts |
| P3 | Semantic Merge Preview | Agent-facing/change | Proposed | Fact-level merge conflict dataset | Semantic diff; branch identity; LT6 |
| P4 | AI-Code Triage | Agent-facing/change | Proposed | Authorship/provenance triage report | N1 provenance; review-load validation |
| P5 | Runtime-Informed Semantics | Boundary/runtime | Speculative | Privacy-preserving correlation pilot | LT7; consent; telemetry minimization |
| P6 | Unknown-Unknowns | Epistemic honesty | Proposed | Anomaly report as hypothesis generator | Coverage baselines; anomaly validation |
| S1 | Comprehension Illusion | Latent/cognitive | Research needed | Misunderstanding-signal research | Privacy; inference risk; user validation |
| S2 | Zombie Tests | Epistemic/testing | Proposed | Test-intent/rot audit report | Test facts; coverage semantics; metric validation |
| S3 | Hidden Coupling | Boundary/latent | Speculative | Cross-service coupling pilot | LT5/LT8; runtime/incident evidence |
| S4 | Workaround Archaeology | Longitudinal/latent | Proposed | Workaround-provenance pilot | LT6; Git/issue linkage; interpretation care |
| S5 | Business-Rule Extraction | Latent/domain | Research needed | Business-rule candidate facts + validation | Stakeholder access; interpretation; privacy |
| S6 | Ready-to-Resume Context | Latent/UX | Speculative | Resume-context prototype | LT6; IDE/privacy model; user validation |

## Contract and prerequisite implications

The synthesis does not create new committed contracts. It does clarify which existing planned contracts gate the most directions.

### Already planned contracts that matter most

- **M1/Q1 structured results and diagnostics:** Required for D1, D2, E6, P2, P6, S2, and most agent-facing exports.
- **Entity identity and temporal history (LT6/LT13):** Required for D3–D6, E2/E5, G1–G4, I2/I3/I6, L1/L2/L6, N2/N3/N6, P1/P5/P6, S4/S6, and much of the ecological framing.
- **Provenance, certainty, and coverage envelope:** Required for D5, E1/E3/E4, G1/G2/G4, I6, N1/N5, P2/P4, S2.
- **Analysis pass and producer contracts:** Required for E1/E3/E6, freshness/decay metadata, and calibration.
- **Plugin trust and sandbox model:** Required for G1/G2 community folds, I2 execution, N1 model artifacts, N5/N6 external data, and sensitive behavioral directions.
- **Interchange and export adapters:** Required for D4, G6, I1–I6, N2, and capsule/distillate ideas.
- **Corpus and benchmark infrastructure:** Required to validate D6, E1/E5/E6, L1/L5/L6, N6, P1/P4/P6, S2/S3/S5.

### Candidate contracts surfaced by the reports

These are **not** added to `integration-contracts.md` yet. They should be proposed only after a bounded probe justifies them.

- Evidence-envelope extensions for coverage, freshness, producer agreement, and calibration.
- Change-plan / fold / crease schema for evidence-typed refactor proposals.
- Loss-ledger schema for translation and distillation.
- Spec-claim facts linking prose requirements to code claims.
- Authorship/provenance facts for human-, AI-, and tool-assisted code.
- Behavioral-surface facts with strict privacy and consent constraints.
- Test-intent and semantic-rot facts.
- Business-rule candidate facts with explicit uncertainty and stakeholder provenance.
- Semantic capsule / knowledge-ark export format.
- Cross-language gloss/mapping records for false friends and translation memory.

## Strategic questions surfaced

The reports repeatedly force questions that the current planning docs leave open. These should be answered before promoting major directions.

1. **Audience and wedge:** Is Strata primarily a developer tool, an agent evidence substrate, an organizational memory system, a scientific instrument, or a commons? The reports assume different answers.
2. **Understanding vs. decision support:** Should Strata optimize for explaining software, or for helping agents/teams decide what to change? P1–P4 and D1 make this a product fork, not just a feature choice.
3. **Scribe vs. hands:** Does Strata stay read-only and evidence-producing, or grow into planning, verification, and eventually write-capable change? G1/G2/I2 make this explicit.
4. **Temporal identity posture:** Is LT6 a feature to build when needed, or the foundation that should shape storage and schema now?
5. **Analysis boundary:** How far beyond the repository should Strata look—dependencies, runtime behavior, issue trackers, production telemetry, non-code domains?
6. **Agent memory vs. retrieval:** Should agent-facing context be stateless evidence packets, durable project memory, or both? Privacy and staleness differ sharply.
7. **Honesty as product:** Can visible ignorance, coverage gaps, and calibration be productized without being misread as a quality score or false assurance?
8. **Latent needs validation:** How does Strata test needs users cannot articulate without surveilling them?
9. **Translation destiny:** Are cross-language meaning, preservation, and compliance core to Strata's identity or a timing-sensitive distraction?
10. **Compliance timing:** Does CRA/SSDF-style evidence mapping justify near-term work, or is it premature until provenance and audit schemas mature?

## Recommended posture

- **Do not promote any direction from this synthesis into the roadmap without a decision record and a bounded probe.**
- **Prefer probes that strengthen epistemic honesty first.** Coverage, calibration, freshness, self-health, and producer-disagreement reports are cheap, reinforce the core value, and de-risk later directions.
- **Use runs 7–8 as a filter.** A far-future direction should name the developer pain it reduces, the mechanism by which it reduces it, and the evidence that would falsify it.
- **Keep write-capable, runtime-informed, cognitive, hosted-memory, compliance-dossier, and non-software directions behind explicit trust/privacy/legal gates.**
- **Treat quantitative claims in the reports as hypotheses.** Where spot-checks exist, use the verification notes above; where they do not, require corpus evidence before relying on them.

### Cheapest probe shortlist

If the project chooses to explore any dreaming direction next, these are the lowest-cost probes that mostly reuse planned contracts rather than requiring new infrastructure:

- D2/E1: coverage + producer-agreement report over one repo.
- E4: freshness/decay terrain report.
- E6: analyzer self-health report.
- G4: spec-claim facts and drift report.
- G6: distillate leakage test.
- I4: false-friend probe for one language pair.
- I6: loss-budget schema and report.
- L5: keystone-dependency centrality report.
- L6: power-law/criticality report.
- L2: burn-severity metric prototype.
- P3: semantic merge conflict dataset.
- P2/Q8: documentation-vs-reality diff.
- S2: test-intent/rot audit.
- S4: workaround-provenance pilot.
- N1/O1: AI-authorship provenance capture.
- N5/O5: CRA/SSDF evidence mapping.
- N4/O4: non-code domain pilot.

These are probes, not commitments. Each should produce a short report with evidence, uncertainty, and a promote/archive/reject recommendation.

## Notable non-developed seeds worth preserving

The reports contain many smaller ideas that were not developed into full directions. They should remain in the reports, but these recurring seeds are worth remembering because they may combine into future directions:

- Living documentation / auditable artifacts.
- Boundary forensics and ecosystem dark matter.
- Semantic passport and knowledge distillate.
- Endangered grammars and language nests.
- Spec/intent binding and decision-to-implementation decay.
- Zone scheduling, guild health, and code husbandry.
- Translation memory, calques, loan translations, and implicitation/explicitation.
- Biomagnification, invasive species, coral symbiosis, soil ecology, watershed pollution.
- Weights-as-code, agent-trace provenance, universal warning symbols, schema-for-behavior.
- Documentation-vs-reality diffs, comment-code divergence, edge-case surfaces.
- Semantic mutation testing, happy-path bias, feature-flag permanence.
- Reviewer-state models, coordination tax, semantic WIP.

## What this synthesis does not do

- It does **not** change the current roadmap, phase plan, or implementation priorities.
- It does **not** mark any direction as committed, scheduled, or approved.
- It does **not** add new contracts to `integration-contracts.md`.
- It does **not** treat report citations as independently verified unless noted in the spot-check table.
- It does **not** recommend write-capable, runtime telemetry, cognitive tracking, hosted agent memory, compliance dossiers, or non-software analysis without separate decision records.

## Related documentation

- [`master-plan.md`](master-plan.md) — cross-horizon roadmap and open questions
- [`long-term-vision.md`](long-term-vision.md) — LT1–LT13 workstreams and product strategy questions
- [`research-backlog.md`](research-backlog.md) — open research questions, including dreaming-derived entries
- [`mid-term-phase-3-4.md`](mid-term-phase-3-4.md) — planned Phase 3–4 work
- [`integration-contracts.md`](integration-contracts.md) — proposed contracts this synthesis references
- [`../reports/README.md`](../reports/README.md) — report conventions and the dreaming series index
- [`../risks-and-unknowns.md`](../risks-and-unknowns.md) — risks and unknowns, including exploratory entries

## Evidence basis

This synthesis is based on a full read of the eight dreaming reports, the current planning documents, decisions, research notes, and targeted external spot-checks of the claims most likely to affect prioritization. Report-internal statistics that were not independently checked remain report-cited.

## Last updated

2026-12-09
