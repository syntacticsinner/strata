# Project Dreaming, Run 3: The Forge — Strata as Something That Changes Software

**Date:** 2026-12-09
**Type:** Exploratory report (third run; not a roadmap, decision record, or commitment)
**Scope:** Fresh possibility-space exploration; this run deliberately breaks the "read-only analyzer" assumption
**Relationship to runs 1–2:** [Run 1](project-dreaming-far-future-2026-12-09.md) explored epistemic infrastructure (agent memory, unknowns, multiverse, preservation, referee, vital signs). [Run 2](project-dreaming-far-future-2026-12-09-run-2.md) explored organism/ecology framings (calibration, intent, stereoscopic semantics, stigmery, epidemiology, MAPE-K). Run 3 asks: *what if Strata's deepest capability isn't understanding code but changing it — safely, visibly, and with evidence?*

## 1. Executive summary

**The project's apparent core.** Unchanged: Strata is a software-understanding platform — typed provenance-carrying facts over six language frontends, build-system parsers, a variant model, analyses, concepts, and a v1 plugin runtime in a Rust workspace. Repo state is unchanged since run 2 (same HEAD, `98af828`).

**The most important possibilities discovered.** All three runs kept Strata in a read-only posture — even the "semantic referee" only *judged* change. Run 3's central discovery is that the evidence infrastructure Strata is building is exactly what *safe automated change* has always lacked:

- **Verified refactoring is a 20-year formal literature** (Maude-based Java refactoring proofs, Isabelle/HOL lambda refactorings, a 2021 systematic mapping of behavior-preservation approaches) that never produced practical tools — because proofs don't scale to real codebases. Strata's niche could be *bounded, evidence-typed* equivalence: not "proven" but "inspectable, with explicit coverage and known deviations."
- **The writing side is already a market.** OpenRewrite/Moderne runs deterministic transformation recipes across thousands of repos with per-PR provenance and compile verification; spec-driven development (GitHub Spec Kit, arXiv SDD survey) is becoming an industry workflow; agentic program proving is advancing so fast that benchmarks are being outpaced. Each creates demand for exactly what Strata produces: evidence about what changed, what it means, and what remains unknown.
- **Permaculture offers a ready-made design philosophy** for a self-maintaining analysis ecosystem — and its central metaphor (observe before intervening, zones by interaction frequency, guilds of mutually-supporting elements, succession over time, value the edges) maps almost suspiciously well onto Strata's existing concepts.

**The central opportunity or question.** Runs 1–2 asked what Strata can *tell* us. Run 3 asks what Strata can *do*. The emerging answer: Strata's evidence-first architecture is unusually well-suited to be the **trust layer for automated change** — the system that doesn't just transform code but carries the proof-of-work for every transformation, honestly bounded. The question becomes: does Strata want to be the *scribe* of software, or its *hands* — and if hands, can it keep the scribe's honesty?

## 2. Project understanding

### What was inspected

- All materials from runs 1–2 (README, AGENTS.md, project-status, risks, glossary, architecture docs, planning docs, research index, reports index, repo structure, prior dreaming reports).
- `git log`/`git status` — confirmed HEAD unchanged at `98af828` since run 2; only the two new dreaming reports are untracked.
- This run's report file (new).

### Project model (carried forward, unchanged)

- **Observed:** Rust workspace (`strata-core`, `strata-frontends`, `strata-cli`); six language frontends (Rust/Python/Go/C/JS/TS); build-model parsers (Makefile, Cargo, CMake, Meson, package.json, CMakePresets, compile_commands.json); SQLite fact store with provenance/certainty/variants/migrations/FTS5; graph + data-flow analyses; concepts with TOML definitions; semantic diff; plugin runtime v1 (trusted-local JSON stdio).
- **Documented:** LT1–LT13 long-term workstreams; evidence-first; "unknown is a result"; automated-refactoring research note recommends Strata *plan/evidence* while specialized tools *edit*.
- **Inferred:** The refactoring research note's division of labor (Strata evidences, others edit) is the current implicit posture — run 3 tests whether that boundary should move.
- **Unknown:** Whether the project wants write-capable ambitions at all; the docs are carefully silent on this (LT-change-planning interface exists in architecture overview's service list, item 13, but no writing-side workstream exists in LT1–LT13).

### New assumption for this run

The user explicitly broadened scope: "the project doesn't need to stay a purely reading analyzer; making changes in various ways and with various goals is also one of many more options." This run treats write/mutate/generate as legitimate far-future directions, while flagging where the current docs implicitly resist them (plugin sandboxing research, "Strata plans, tools edit" recommendation).

## 3. Inspiration research

Four searches in domains disjoint from runs 1–2 (which covered archaeology, preservation, bitemporal KGs, ecology metrics, agent indexing, SLSA, SPLs, due diligence, endangered languages, memory techniques, stigmergy, digital legacy, calibration, rationale capture, autonomic computing, epidemic models).

### 3.1 Verified program transformation and synthesis

- **"Formal Specification and Verification of Java Refactorings"** (Garrido & Meseguer, SCAM 2006, doi.org/10.1109/scam.2006.16) — executable Maude semantics used to formally specify refactorings and prove two behavior-preserving; notes extensibility by composition of verified refactorings.
- **"On Preserving the Behavior in Software Refactoring: A Systematic Mapping Study"** (Information and Software Technology, 2021, doi.org/10.1016/j.infsof.2021.106675) — taxonomy of behavior-preservation approaches (formal verification, language transformation, dynamic analysis, manual); concludes approaches are fragmented and "several possible strategies can be combined"; some refactoring types under-researched.
- **Mechanical verification of refactorings** (Isabelle/HOL, ACM 2007) and the **verified-refactoring** GitHub collection (Dafny/ACL2/Lean/CompCert examples) — proofs exist but are per-language, expert-driven, and don't scale to production codebases.
- **Certified program synthesis / vericoding** (doi.org/10.1145/3832783.3837559, LeetProof on Velvet/Lean) and **"Automatically Engineering Trusted Software" roadmap** (doi.org/10.1145/3779132) — requirements→specs→code→proofs pipeline; multi-modal verification.
- **"Agentic Proving for Program Verification"** (arXiv 2605.23772) — Claude Code agentic proving on CLEVER (Lean 4): 98.8% valid specs, 87.5% certified implementations, 98.1% end-to-end; authors note benchmarks are being *outpaced* and evaluation methodology must evolve.

*Connection:* behavior preservation is provably hard and practically unsolved at scale; verification is advancing faster than evaluation. Strata's bounded-evidence approach sits exactly in the gap between "no guarantee" and "full proof."

### 3.2 Automated large-scale change (the writing-side market)

- **OpenRewrite/Moderne** (docs.openrewrite.org, moderne.ai) — deterministic recipes on Lossless Semantic Trees; compile-verification recipe; per-PR provenance/audit trail; seven named safeguards (deterministic rules, unit tests, open-source validation, compile verification, CI status, incremental change); "Code Genome Project" recipe catalog; agent tools; commercial platform for thousands of repos.
- *Connection:* validates demand for safe automated change AND shows the state of the art: per-language (Java-first), recipe-based, compile-check-verified, provenance-trailed — but not cross-language, not evidence-typed beyond pass/fail, not variant-aware. Strata's differentiators would be exactly those.

### 3.3 Permaculture design

- **Bill Mollison & David Holmgren's 12 principles** (savoursoilpermaculture.com PDF; NC State Extension; permacultureeducation.org) — observe & interact (the *primary* tool is the designer's observation), catch & store energy, obtain yield, self-regulation & feedback, use & value renewables, produce no waste, design from patterns to details, integrate don't segregate, use small & slow solutions, use & value diversity, use edges & value the marginal, creatively use & respond to change.
- **Zones 0–6** — areas of decreasing human-interaction frequency radiating from center; **sectors** — off-site energies to mitigate/enhance; **guilds** — mutually-supporting plant communities; **succession** — time as a design element, climax species planted early, pulsed not continuous.
- *Connection:* zones map to analysis profiles (editor/cli/ci/corpus/deep already exist in LT4); "observe and interact" is evidence-first restated; "value the marginal/edges" is boundary modeling; succession is architecture evolution planning. Permaculture is a complete design philosophy waiting for a substrate.

### 3.4 Geographical indications and appellations

- **WIPO GI introduction** (wipo.int/edocs/pubdocs/en/wipo_pub_952_2021.pdf) and **EU GI schemes** (agriculture.ec.europa.eu) — PDO/PGI/GI legal frameworks: a sign identifies a product as originating in a territory where its qualities/reputation are *essentially attributable to that origin*; codes of practice specify conditions; Lisbon Agreement protects appellations of origin; appellations needn't be place-names (Reblochon, Vinho Verde).
- *Connection:* SBOM answers "what ingredients"; appellation would answer "under what conditions of origin" — a legal-grade frame for code provenance/authenticity that goes beyond ingredient lists to *terroir*: how, where, by whom, under what constraints the code was produced.

## 4. Dreaming overview

### Lenses used (all disjoint from runs 1–2)

1. **The writing hand** — transformation, generation, repair, migration; what Strata *does* to code, not just what it sees. (User-suggested expansion.)
2. **Agriculture/permaculture** — zones, guilds, succession, edges, fallow, compost, terracing, swales, seed libraries, selective breeding.
3. **Craft/material transformation** — forging/tempering, pottery/kiln, origami folding, bonsai pruning, calligraphy, distillation.
4. **Symbiosis/ecology literal** — lichen (code+docs as composite), fermentation cultures (sourdough mother), coral bleaching, mycorrhizal exchange.
5. **Gastronomy/terroir** — vintage, appellation, sommelier pairings, tasting menus.
6. **Organizational/diplomatic** — treaties between teams, confessional anonymity, therapy, choreographed releases, committees.
7. **Pedagogy/games** — procedural exercise generation, boss fights, speedruns, ARGs.
8. **Body/surgery** — transplant, graft rejection, scaffolding, understudies.
9. **Time/lifecycle** — vintage, aging, cellaring, seed viability.
10. **Assumption reversals** — what if the fact store were a *medium* others write through? What if Strata's outputs were *rejected* by design? What if understanding were the *byproduct* of change rather than its prerequisite?

### Range of possibilities

~40 ideas (ledger §10), including: *proof-carrying changes*, *origami equivalence*, *permaculture zones for analyses*, *spec-anchored drift detection*, *code appellations*, *the distillery*, *lichen documentation*, *coral bleaching early-warning*, *the confessional*, *transplant surgery*, *the beekeeper's swarm*, *seed libraries with germination tests*, *bamboo scaffolding that dissolves*, and *the kiln stamps of provenance*.

### Constraint suspension

Same protocol: feasibility, cost, safety, and fit bracketed during generation. The writing-side ideas deliberately violate the current "Strata plans/evidences, others edit" posture to test where the boundary should actually sit.

## 5. Developed possibilities

Six directions. This run's mix deliberately centers the writing/mutation side while keeping one framing direction (permaculture) and one legal/speculative direction (appellation) and one IP/privacy direction (distillery).

### G1 — The Forge: Proof-Carrying Changes

**Concept.** The inverse of the semantic referee (run-1 D5): instead of judging changes others propose, Strata *proposes changes and carries the evidence for them*. A "proof-carrying change" is a transformation bundled with its semantic-diff evidence: what was matched, what evidence type supports preservation (call-graph isomorphism, dataflow equivalence over documented subset, variant coverage), what is explicitly *not* covered, and what could contradict the claim. The change doesn't claim safety — it claims *inspectable boundedness*.

**Connection.** Run-1 D5 built the evidence vocabulary; G1 gives it hands. The automated-refactoring research note's division of labor ("Strata plans/evidences, specialized tools edit") becomes a *pipeline*: Strata generates the change plan + evidence requirements; a codemod/language tool executes the mechanical edit; Strata verifies the post-state against the pre-state evidence. OpenRewrite/Moderne proves the market and the pattern (deterministic recipes + compile verification + per-PR provenance); Strata's differentiators are cross-language scope, variant-awareness, and evidence-*typing* rather than pass/fail verification.

**What would need to be true.** Stable entity identity across revisions (LT6 — the same prerequisite as D5); a change-plan schema (versioned, like `strata-entities/1`); at least one execution partner (codemod tool or plugin); safety posture — Strata proposes, humans/CI dispose; legal/ethical clarity on automated change liability.

**Benefits/risks.** Benefits: mass migrations (language upgrades, framework shifts, API deprecations) become evidence-auditable at organizational scale; AI-assisted change gets a provenance layer the ecosystem currently lacks; the "semantic referee" finally has something to referee *from*. Risks: even bounded claims get over-trusted; a buggy transformation engine with good evidence UI is more dangerous than a bad one without; scope creep toward "Strata rewrites your codebase" against the project's careful posture.

**Stages.** (a) change-plan schema + evidence requirements vocabulary (pure spec work); (b) `strata plan-change` producing evidence-typed proposals on fixtures (no execution); (c) post-state verification against pre-state evidence (the referee half, already D5); (d) opt-in execution via plugin/codemod boundary; (e) organizational-scale pilots.

**Experiment.** Take a known-safe refactoring (rename, extract-method) on a fixture: hand-write the "proof-carrying change" envelope (pre-state facts, transformation, post-state verification, coverage statement); check whether a reviewer trusts it *more* than "tests pass."

**Speculation:** grounded at stages (a)–(c); execution stages ambitious. This is the boldest departure from current posture — flagged as such.

### G2 — Origami: The Equivalence Catalog

**Concept.** Origami is the art of transforming a sheet into new forms *without adding or removing material* — behavior preserved, structure folded differently. This direction builds a catalog of **fold-types**: semantics-preserving transformation classes (extract, inline, move, rename, widen/narrow visibility, reorder-independent operations), each defined by (a) its applicability conditions, (b) its required evidence, (c) its known-invalid cases, and (d) its "crease pattern" — the machine-checkable signature that the fold was executed correctly. Composition rule: folds compose only when their crease patterns are compatible — giving safe-by-construction change sequences.

**Connection.** The 2021 systematic mapping study shows behavior-preservation approaches are fragmented across formal verification, transformation, and dynamic analysis with no unified catalog; Garrido & Meseguer showed verified refactorings compose. Strata's contribution would be a *practical* catalog: bounded evidence per fold rather than full proofs, honest about coverage (each fold declares what it does NOT preserve). This is the theoretical foundation under G1 — G1 is the hand, G2 is the grammar of gestures.

**What would need to be true.** A fold-type schema; per-language applicability evidence (which folds are safe in Rust vs. Python vs. C); the semantic-diff machinery to generate crease patterns; integration with the concept system (folds as named, versioned, testable definitions — concept-file precedent).

**Benefits/risks.** Benefits: turns "is this refactoring safe?" from a vibe into a queryable catalog; each fold accumulates evidence over time (fold X has been applied N times with M known deviations); pedagogically valuable — the catalog *teaches* what transformations preserve meaning. Risks: catalog completeness is unbounded; per-language semantic differences mean folds don't transfer cleanly; temptation to claim more preservation than evidence supports (the cardinal sin evidence-first exists to prevent).

**Stages.** (a) fold-type schema + 3–5 folds for one language (rename/extract/inline — the safest); (b) crease-pattern generation on fixtures; (c) fold composition rules; (d) cross-language fold portability study; (e) community fold contributions via plugin boundary.

**Experiment.** Implement "rename entity" as a fold with crease-pattern evidence on the vertical-slice fixture; deliberately break the fold (rename only some occurrences) and verify the crease pattern *detects* the incomplete fold. A fold that can't detect its own failure is worthless — this tests the core claim cheaply.

**Speculation:** ambitious but the most intellectually honest writing-side direction; stage (a)–(b) are genuinely near-term.

### G3 — Permaculture Substrate: Zones, Guilds, and Succession for the Analysis Ecosystem

**Concept.** Adopt permaculture's 12 principles as Strata's *design philosophy for its own analysis ecosystem* — not as metaphor decoration but as operational structure:

- **Observe & interact** = evidence-first (already the primary principle — permaculture names it the *primary design tool*).
- **Zones 0–6** = analysis profiles by interaction frequency: zone 0 = the fact store itself (always warm), zone 1 = editor-query analyses (frequent, cheap), zone 2 = CLI batch (daily), zone 3 = CI/corpus (periodic), zone 4 = deep reasoning (rare, expensive), zone 5 = wild/experimental analyses (observe only, never act), zone 6 = external/untrusted inputs.
- **Guilds** = concept-definition clusters: mutually-supporting entity groups (a "guild" might be auth-related entities whose concept definitions reinforce each other; guild health = coverage coherence).
- **Succession** = planned architecture evolution: plant the climax species (target architecture) early as dormant concept definitions, hold back weeds (legacy patterns) with mulch (abstraction layers), pulse disturbance (scheduled deep analyses) rather than continuous churn.
- **Use edges & value the marginal** = boundary modeling (LT5) — the edges between languages/modules/ecosystems are the most productive real estate, exactly as permaculture predicts.
- **Produce no waste** = unknowns are not waste: unanalyzable regions become compost for future frontends (structured gaps feed later analysis).
- **Catch & store energy** = caching/incrementality — store the energy of past analysis for reuse.

**Connection.** This is a *framing* direction: it doesn't add a feature so much as name the design space Strata already inhabits. Permaculture's zone system gives the LT4 analysis profiles (editor/cli/ci/corpus/deep) a richer grammar; its succession model gives LT6 longitudinal intelligence a horticultural logic; its guild concept gives the concept system a social structure. The output would be a design-principles document plus possibly zone-aware scheduling.

**What would need to be true.** Nothing technical for the framing itself; for operationalization, the analysis-pass contract (now exists — `core::passes`) needs zone/frequency metadata, and guilds need a schema.

**Benefits/risks.** Benefits: a coherent philosophy that unifies scattered decisions; communicates the project's values in a language gardeners (and increasingly, sustainability-minded engineers) already speak; zone model could genuinely improve scheduling/resource allocation. Risks: metaphor drift — permaculture principles could be invoked to justify anything; zone assignments are subjective; the framework is agricultural and software isn't soil (though "it's the connections that matter" — relative location — is literally Strata's graph thesis).

**Stages.** (a) design-principles essay mapping the 12 principles to existing Strata decisions (pure documentation); (b) zone metadata on `AnalysisPass` records; (c) guild schema for concept clusters; (d) succession-planning experiments on corpus pilots.

**Experiment.** Take one real corpus project and "observe" it permaculturally: where are the edges (boundaries)? which zones would analyses occupy? does the zone model reveal any misallocation in the current pass registry?

**Speculation:** the framing is near-term cheap; operationalization is ambitious. This direction's real product is *clarity*, not code.

### G4 — Spec-Anchored Drift: The Provenance Layer for Spec-Driven Development

**Concept.** Spec-driven development (GitHub Spec Kit: specify→plan→tasks→implement→converge; the arXiv SDD survey's spec-first/spec-anchored/spec-as-source taxonomy) is becoming an industry workflow for AI-assisted coding. Its known failure mode, stated in the SDD literature itself: "the spec stops matching the feature after a few changes" — *drift*. Agentic program proving (98.8% valid specs on CLEVER) makes spec→code→proof pipelines viable, which makes spec-code *alignment* the new bottleneck. This direction makes Strata the **drift detector and provenance layer for intent**: bind spec artifacts to entities, track whether code still satisfies spec claims, detect when implementation diverges from stated intent, and carry the evidence chain spec→code→proof.

**Connection.** Run-2 E2 (Intent Layer) captured *rationale*; G4 captures *specification* — the formal-ish "what" that SDD workflows produce. The concept system (TOML definitions, versioned) is a natural spec-binding substrate; semantic diff detects code drift; provenance links spec versions to code revisions. This is the writing-side complement to E2: intent is *why*, spec is *what*, and Strata verifies the *is* still matches the *ought*.

**What would need to be true.** A spec-artifact schema (acceptance criteria as checkable claims — the SDD examples show they're already structured); spec→entity binding (which entities implement which claims); drift facts (claim satisfied/violated/unknown per revision); the LT6 temporal identity to track claims across refactors.

**Benefits/risks.** Benefits: SDD workflows get the missing feedback loop (spec drift detection); AI-generated code gets an intent-alignment audit trail; regulated industries get spec-traceability evidence. Risksinevitable: specs themselves drift (who updates them?); acceptance criteria are often uncheckable in practice; could become another documentation-burden tool if binding isn't automatic.

**Stages.** (a) spec-claim fact family + TOML/YAML spec format; (b) `strata spec-drift` report on fixtures with hand-written specs; (c) automated claim-checking for checkable criteria (existence, signature, behavior subset); (d) integration with Spec Kit/GitHub workflow artifacts as imported evidence.

**Experiment.** Take a small feature with a Spec-Kit-style spec; implement it; introduce a deliberate drift (change behavior without updating spec); check whether Strata's drift report catches it *and* whether the report's "unknown" regions match where checking is genuinely impossible.

**Speculation:** grounded-to-ambitious; the SDD timing makes this the most *currently relevant* direction in run 3.

### G5 — Appellation: Terroir and Origin Certification for Code

**Concept.** SBOM lists ingredients; SLSA attests build provenance; but neither answers *terroir* — the qualitative link between a piece of code and the specific conditions of its production: which project, which team, which toolchain, which review culture, which era. Geographical-indication law (PDO/PGI/Lisbon Agreement) provides a ready legal frame: an appellation certifies that a product's qualities are *essentially attributable to its place of origin*. This direction explores **code appellations**: versioned "codes of practice" per project/ecosystem, against which Strata facts attest conformance — "this module was produced under conditions X, verified by evidence Y, at quality level Z." Not a legal certification (that needs lawyers and institutions) but the *technical substrate* one would require.

**Connection.** Provenance fields already record producer/version/revision; variants record conditions; concepts record quality-relevant structure. What's missing is the *codified standard* — the "code of practice" that an appellation would reference — and the attestation mechanism linking facts to it. Run-1's "semantic passport" and run-2's estate-planning ideas are adjacent; this is the *legalistic* framing.

**What would need to be true.** A code-of-practice schema (what conditions matter: review density, test coverage, provenance completeness, toolchain pinning); attestation facts linking code regions to practice conformance; governance model for who defines practices (project? community? consortium?); legal research on whether code GI-like protection is coherent.

**Benefits/risks.** Benefits: supply-chain authenticity beyond ingredient lists; due-diligence "how was this made" becomes queryable; open-source quality signaling with evidence rather than badges; potential foundation for a "code appellation" ecosystem. Risks: certification schemes capture regulators and become theater; "terroir" claims could be gamed; legal framework may not map (code isn't a "product of a territory" in the GI sense — though "produced in the territory of project X under its practices" is a defensible analogy); premature without users.

**Stages.** (a) code-of-practice schema + one example practice definition; (b) conformance-attestation facts on fixtures; (c) `strata appellation` report ("this codebase conforms to practice P at level L, evidence: ..."); (d) legal/standards research; (e) pilot with one friendly project.

**Experiment.** Write a one-page "code of practice" for a real project (e.g., "all public functions have concept definitions; all facts carry producer provenance; variants are declared"); run Strata over it; see what conformance attestation looks like and whether it's meaningful or vacuous.

**Speculation:** ambitious-to-speculative; the legal frame is genuinely novel for this domain but unproven.

### G6 — The Distillery: Essence Without Source

**Concept.** Distillation extracts the functional spirit of a substance while leaving the bulk behind. This direction explores **semantic distillation**: extracting a codebase's functional essence — concepts, contracts, data flows, behavioral invariants, provenance — into a compact "distillate" that preserves *utility* while shedding *expression*. The use case that makes it concrete: the M&A "blind scan" practice (run-1 research) where source code cannot leave the seller's environment; a distillate could answer due-diligence questions ("how complex? how coupled? how tested? what's the bus factor of understanding?") without exposing source. Same mechanism serves IP-sensitive sharing, preservation (essence survives format death), and agent context (a distillate is the ultimate context budget).

**Connection.** Concepts + coverage + provenance + entity profiles already form a partial distillate (`strata-entities/1` export is a primitive version). The far-future version is deliberate: a designed "distillate format" with explicit fidelity guarantees — what it preserves, what it loses, what questions it can and cannot answer.

**What would need to be true.** A distillate schema with fidelity annotations per section; privacy analysis (can a distillate leak source-derived expression? almost certainly yes at some level — needs a leakage model); a consumer contract (what questions distillates answer).

**Benefits/risks.** Benefits: enables understanding-sharing where source-sharing is impossible (the blind-scan market is real); preservation (essence outlives format); agent context efficiency. Risks: distillates WILL leak — architecture fingerprints can identify projects; "essence without expression" is philosophically fraught (is the map the territory?); could enable surveillance-by-proxy if misused.

**Stages.** (a) distillate schema design + fidelity annotations (spec work); (b) `strata distill` prototype on fixture (concepts+entities+coverage only); (c) leakage analysis (can the distillate re-identify the project?); (d) blind-scan-style pilot.

**Experiment.** Generate a distillate for a fixture; ask "can you identify the project/language/domain from this alone?" If yes, the fidelity dial needs redesign. Cheap and decisive.

**Speculation:** speculative but with a real market hook (blind scans); the leakage question is the make-or-break unknown.

## 6. Idea evolution

- **Run-1 seeds revisited:**
  - *Semantic Referee (run-1 D5)* → **The Forge (G1)**: the referee gains hands. Run-1's "Strata plans/evidences, tools edit" boundary is preserved as a *pipeline stage*, not a wall — Strata proposes + evidences, partners execute, Strata verifies. The division of labor becomes choreography rather than boundary.
  - *Automated refactoring research note* → G1/G2 operationalize its recommendation; the note's caution ("don't become an unsafe universal rewriting engine") is honored by making every change evidence-typed and bounded.
  - *Concept definitions* → G2's fold catalog uses the same versioned-TOML mechanism; G3's guilds give concepts a social structure; G4's spec-claims extend the same pattern to intent.
  - *Agent memory (run-1 D1)* → G4 adds the missing half: agents need not just *what was learned* but *whether code still matches intent* — spec-drift is memory-invalidation for specifications.
- **New combinations:**
  - Origami (art) × behavior-preservation literature × semantic diff → G2.
  - Permaculture (agriculture) × analysis profiles + concept system + LT5 boundaries → G3.
  - SDD/spec-kit (industry workflow) × intent facts + temporal identity → G4.
  - GI law (legal) × provenance + variants + concepts → G5.
  - Distillation (chemistry) × blind-scan market + context budgets + preservation → G6.
- **Set aside (seeds preserved):**
  - *Transplant surgery* — moving modules between systems with graft-compatibility matching; lovely but needs LT6 entity portability first; noted as a G1/G2 consumer.
  - *The confessional / codebase therapy* — anonymous intent capture and therapeutic framing; ethically interesting (safe confession channels) but thin mechanism; the "safe channel for intent" seed folds into G4's spec-binding.
  - *The beekeeper's swarm* — agent swarms coordinated via Strata; run-2's stigmergy (E4) already covers the mechanism; the "queen" framing is decorative.
  - *Bamboo scaffolding* — temporary analyses that self-dissolve after migration; nice lifecycle idea, thin mechanism; noted for scheduler design.
  - *Seed library / germination tests* — pattern viability over time; overlaps LT8 external models + G5 appellation; the "germination test" (does this pattern still work in new soil?) is a nice experiment idea for concept definitions.
  - *Selective breeding* — propagating successful patterns across a portfolio; needs multi-project infrastructure (federation, unresolved).
  - *The kiln / pottery* — compilation-as-firing metaphor; the "kiln stamp" (build attestation) seed is real but SLSA/in-toto already occupies it.
  - *Call-and-response liturgy* — review rituals; UX not substrate.
  - *The understudy* — approximation disclosure; already covered by certainty labels.
  - *The astrolabe* — bearing/navigation instrument; overlaps run-1's agent tools.
  - *Codebase seance* — querying past architectures; historical model territory.
  - *Fallow fields / crop rotation* — scheduled deprecation cycles; folds into G3's succession model.
  - *Swales/keyline* — data-flow buffering; overlaps LT2 effect/resource models.
  - *Terracing* — abstraction-layer earthworks; overlaps G2's fold catalog (terrace = a fold type).
  - *The sommelier/pairing menu* — curated analysis-code pairings; charming UX, thin mechanism.
  - *Vintage/terroir report* — standalone product; folds into G5.
  - *Lichen documentation* — docs+code as inseparable composite; beautiful metaphor for concept-binding but no new mechanism beyond G4's spec-binding.
  - *Coral bleaching early-warning* — knowledge-loss event detection; overlaps run-2 E6 self-health + run-1 D6 vital signs.
  - *The Tamagochi* — ambient pet showing codebase state; delightful but needs the semantic graph stable first; noted for Phase 3+ UX.
  - *Distillation's inverse (the mother culture)* — Strata as living starter kept alive; folds into run-2 E4 ecology.
  - *Procedural exercise generation* — pedagogy use; needs corpus + exercise format; noted as education-sector option.
  - *Diplomacy layer* — cross-team negotiated change; needs multi-tenant governance; noted.
- **Return to earlier phases:** the SDD/spec-kit search (Phase 2, item 3.1–3.2 adjacent) caused G4's promotion — spec-driven development's drift problem is exactly Strata's spec-binding opportunity; the search happened in Phase 5 territory but its result was strong enough to develop. The verified-refactoring literature confirmed G2's feasibility gap rather than duplicating it.

## 7. Research and evidence

### What the research established

- **Behavior preservation is formally studied but practically unsolved.** Garrido & Meseguer (SCAM 2006) proved two Java refactorings correct in Maude; Isabelle/HOL work verified lambda-calculus refactorings; the 2021 systematic mapping study found fragmented approaches with gaps and complementarity. *Supports G2 — and warns that full proofs don't scale; bounded evidence is the pragmatic middle.*
- **Certified synthesis is advancing faster than its evaluation.** LeetProof/multi-modal verification; the "trusted software" roadmap; agentic proving on CLEVER hitting 98.8% spec validity with authors noting benchmarks are outpaced. *Supports G4's timing — spec→code→proof pipelines are real and need drift/provenance infrastructure.*
- **Automated large-scale change is a proven market with a specific shape.** OpenRewrite/Moderne: deterministic recipes, compile verification, per-PR provenance, seven safeguards, agent tools, thousands-of-repos scale. *Validates G1's market AND defines the bar: Strata must offer what recipes can't — cross-language, variant-aware, evidence-typed, provenance-complete change.*
- **Spec-driven development is an emerging industry workflow with a known failure mode.** Spec Kit's five-phase process; the SDD survey's taxonomy; the literature's own warning that specs drift. *Supports G4 — drift detection is the unmet need.*
- **Permaculture is a complete, mature design philosophy** with 12 principles, zone/sector/guild/succession structure, and 50+ years of practice. *Supports G3 — the mapping to Strata concepts is unusually clean.*
- **GI/appellation law provides a real legal frame** for origin-linked quality certification (PDO/PGI/Lisbon; WIPO; EU schemes). *Supports G5's plausibility as a technical substrate, though legal mapping is unproven.*

### What it did not establish

- Whether bounded evidence-typed change claims will be trusted more than "tests pass" (G1/G2 — the core experiment).
- Whether developers will maintain specs/spec-claims when the tooling makes drift *visible* but not *prevented* (G4).
- Whether "terroir" claims for code survive contact with gaming/adversarial behavior (G5).
- Whether distillates can be made leakage-safe (G6 — the decisive unknown).
- Whether permaculture's agricultural metaphors illuminate or obscure software structure (G3 — subjective).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations; observed repo state; OpenRewrite/Moderne's public documentation; SDD literature's own drift warnings.
- **Inference:** that Strata's evidence vocabulary is the missing layer for safe automated change; that spec-drift is the binding constraint on SDD at scale; that permaculture zones map to analysis profiles without distortion.
- **Speculation:** every "appellation," "distillate," "forge" framing beyond the near-term schema/prototype stages; all claims about market demand for evidence-typed change; the claim that bounded evidence outperforms full proofs in practice (plausible, untested).

## 8. Risks, tradeoffs, and open questions

### Technical

- **Write-capable scope is a cliff, not a slope.** G1/G2/G4 all require the semantic-diff + entity-identity + evidence machinery to be *correct enough to bet changes on* — a higher bar than "correct enough to describe." The LT6 identity prerequisite is load-bearing for all three.
- **Evidence-typed ≠ evidence-sufficient.** A fold's crease pattern can be machine-checkable and still miss behavioral edge cases (concurrency, undefined behavior, dynamic dispatch). The catalog must be loud about its blind spots or it becomes a false-assurance engine — the same risk as run-1 D5, amplified by having hands.
- **Spec-binding UX is the historical failure mode.** QOC/rationale tools died of capture burden; spec-claim binding must be automatic or near-automatic to survive.
- **Distillate leakage is probably inevitable at some fidelity.** G6's value proposition depends on finding the fidelity dial where utility survives but re-identification doesn't — may not exist.

### Social / ethical / legal

- **Automated change liability.** If Strata proposes changes with evidence, who is responsible when evidence is wrong? The "plans, doesn't execute" boundary is a legal shield; crossing it needs explicit governance.
- **Appellation capture.** Certification schemes tend to be captured by incumbents; a "code of practice" could become a moat for whoever defines it.
- **Distillate surveillance.** Essence-without-source could enable understanding-extraction from code you can't see — dual-use; needs the same privacy analysis as run-1's semantic passport, sharper.
- **Spec-driven drift accountability.** If Strata detects spec-code drift, does the spec-owner or code-owner bear responsibility? New accountability surface.

### Environmental

- **Change has a carbon cost too.** Mass migrations consume CI compute; evidence-generation adds analysis cost. The "green understanding" note from run 2 applies doubly to change.

### Open questions run 3 adds

1. **Is Strata a scribe or a pair of hands?** The docs are silent; the user prompt suggests openness. This is now the sharpest strategic question across all three runs.
2. **Where does "bounded evidence" sit on the trust spectrum?** Between "tests pass" (weak) and "formal proof" (strong but impractical) — is the middle defensible?
3. **Does the project want a catalog it doesn't fully control?** G2's fold catalog invites community contributions — a governance question the plugin trust tiers (LT12) already anticipate.
4. **Can essence exist without expression?** G6's philosophical question has practical stakes: if distillates always leak, the blind-scan use case dies.

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| H1 | Hand-write a proof-carrying change envelope for a safe refactoring on the fixture; reviewer trust comparison vs. "tests pass" | G1 | Low | Whether evidence-typed change claims are trusted more than test-passing |
| H2 | Implement "rename entity" fold with crease-pattern detection; deliberately under-apply it; verify detection | G2 | Low-medium | Whether folds can detect their own failure — the core viability test |
| H3 | Permaculture observation of one corpus project: map zones/guilds/edges onto actual structure | G3 | Low | Whether the metaphor illuminates or obscures |
| H4 | Spec-Kit-style spec + deliberate drift injection; check drift-report detection and unknown-region honesty | G4 | Low-medium | Whether spec-binding catches real drift and admits its limits |
| H5 | One-page code-of-practice for a real project; conformance-attestation report | G5 | Low | Whether appellation-style certification is meaningful or vacuous |
| H6 | Generate distillate for fixture; attempt project re-identification | G6 | Low | Whether essence-without-source is feasible or leaks |
| H7 | Fold-composition test: chain two folds (rename→extract) and check crease-pattern compatibility logic | G2 | Medium | Whether safe-by-construction composition works in practice |

**Dependencies:** LT6 entity identity across revisions (G1/G2/G4 all need it); semantic-diff maturity (G1/G2); spec-claim schema design (G4); legal research (G5); privacy/leakage model (G6); plugin trust tiers for any community fold contributions (G2 far-future).

## 10. Idea ledger (run 3)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | The Forge / Proof-Carrying Changes | Transformations bundled with typed, bounded evidence | Writing-side expansion + OpenRewrite market | **Developed (G1)** |
| 2 | Origami Equivalence Catalog | Fold-types with machine-checkable crease patterns; composable safe change | Origami art + behavior-preservation literature | **Developed (G2)** |
| 3 | Permaculture Substrate | 12 principles → zones/guilds/succession/edges for analysis ecosystem | Permaculture design + analysis profiles | **Developed (G3)** |
| 4 | Spec-Anchored Drift | Spec→code→proof provenance; drift detection for SDD workflows | SDD/spec-kit + vericoding research | **Developed (G4)** |
| 5 | Appellation/Terroir | Origin certification: codes of practice + conformance attestation | GI law + provenance/variants | **Developed (G5)** |
| 6 | The Distillery | Essence-without-source distillates for blind scans/preservation/context | Distillation + M&A blind-scan market | **Developed (G6)** |
| 7 | Transplant Surgery | Module moves with graft-compatibility matching | Surgery metaphor + LT6 | Set aside — needs entity portability |
| 8 | The Confessional | Anonymous safe-channel intent capture | Therapy metaphor + E2 | Combined → G4 safe-binding seed |
| 9 | Codebase Therapy | System as patient; Strata as counselor | Therapy metaphor | Set aside — thin mechanism |
| 10 | Beekeeper's Swarm | Agent swarms coordinated via Strata hive infrastructure | Beekeeping + stigmergy | Combined → run-2 E4 |
| 11 | Bamboo Scaffolding | Temporary analyses that self-dissolve post-migration | Construction metaphor | Set aside — lifecycle idea for scheduler |
| 12 | Seed Library/Germination | Pattern viability testing over time | Agriculture + LT8 | Evolving — concept-definition experiment |
| 13 | Selective Breeding | Propagating successful patterns across portfolio | Agriculture + federation | Set aside — needs multi-project infra |
| 14 | Kiln/Stamp | Compilation-as-firing; kiln stamps as build attestation | Pottery + SLSA | Set aside — SLSA occupies the space |
| 15 | Call-and-Response | Architecture review as liturgical ritual | Ritual + pedagogy | Set aside — UX not substrate |
| 16 | Bonsai Pruning | Dead-code removal as aesthetic discipline | Horticulture | Set aside — design value |
| 17 | Ikebana | Concept arrangement as composition with negative space | Flower arranging | Set aside — overlaps G3 edges |
| 18 | Fallow Fields | Scheduled deprecation/rotation cycles | Agriculture | Combined → G3 succession |
| 19 | Swales/Keyline | Data-flow buffering via contour interventions | Permaculture water | Set aside — overlaps LT2 effects |
| 20 | Terracing | Abstraction-layer earthworks on complexity slopes | Permaculture earthworks | Combined → G2 fold types |
| 21 | Sommelier/Pairing | Curated analysis-code pairings | Gastronomy | Set aside — charming UX |
| 22 | Vintage/Terroir Report | Standalone code-characterization product | Gastronomy + G5 | Combined → G5 |
| 23 | Lichen Docs | Docs+code as inseparable composite organism | Symbiosis | Set aside — metaphor for spec-binding |
| 24 | Coral Bleaching | Knowledge-loss event early warning | Marine biology + E6 | Combined → run-2 E6/E5 |
| 25 | Tamagochi | Ambient pet showing codebase state | Virtual pet + ambient UX | Set aside — premature; Phase 3+ candidate |
| 26 | Mother Culture | Strata as living starter kept alive/fed/shared | Fermentation | Combined → run-2 E4 |
| 27 | Procedural Exercises | Generated learning scenarios from semantic fabric | Games + pedagogy | Evolving — education-sector option |
| 28 | Diplomacy Layer | Cross-team negotiated change via evidence broker | IR/international relations | Set aside — governance unresolved |
| 29 | The Astrolabe | Bearing/navigation instrument for questions | Navigation instruments | Set aside — overlaps run-1 agent tools |
| 30 | Codebase Séance | Querying past architectural "ghosts" | Séance + history | Set aside — historical model |
| 31 | Understudy | Approximation disclosure for expensive analyses | Theater | Set aside — certainty labels cover it |
| 32 | Distillate Inverse | Essence→reconstitution (reverse distillation) | Chemistry | Speculative — probably impossible/leaky |
| 33 | Mycorrhizal Exchange | Projects trading verified knowledge via Strata | Mycology + federation | Set aside — governance unresolved |
| 34 | Hot Compost | Scheduled aggressive decomposition of dead code | Composting + senescence | Combined → run-2 E4 decay |
| 35 | The Calling | Summoning entities into working sets for tasks | Ritual + committees | Set aside — overlaps agent tools |
| 36 | Origami Proof | Formal fold-verification (stronger than G2's bounded version) | Origami + formal methods | Evolving — G2's aspirational endpoint |
| 37 | Zone Scheduler | Interaction-frequency-aware analysis scheduling | Permaculture zones + LT4 profiles | Evolving — G3 operationalization |
| 38 | Guild Health | Concept-cluster coherence metrics | Permaculture guilds + concepts | Evolving — G3 operationalization |
| 39 | Proof-Carrying Spec | Specs that carry their own verification evidence | Vericoding + G4 | Combined → G4 |
| 40 | The Rejection Panel | Changes that must survive adversarial review before merge | Peer review + evidence | Evolving — G1 governance layer |

## 11. Closing synthesis

### What run 3 adds to the three-run arc

Runs 1–2 established Strata's substrate: epistemic infrastructure (run 1) and organism/ecology framings (run 2). Run 3 tested the boundary the docs had quietly drawn — *analyzer, not actor* — and found the substrate is arguably *better* suited to safe change than to more analysis:

- **The evidence vocabulary runs 1–2 built is exactly what automated change lacks.** OpenRewrite proves the market; verified-refactoring literature proves the formal gap; bounded evidence-typed change (G1/G2) is the pragmatic middle neither side occupies.
- **Spec-driven development created a timing window.** SDD workflows are proliferating with a known drift failure; agentic proving is outpacing benchmarks; the spec→code→proof pipeline needs a provenance/drift layer that doesn't exist. G4 is the most *currently relevant* direction across all three runs.
- **Permaculture turned out to be the project's design philosophy waiting to be named.** "Observe and interact" is evidence-first; zones are analysis profiles; succession is longitudinal intelligence; edges are boundary modeling. G3 costs almost nothing and clarifies everything.
- **The appellation/distillery directions probe the legal and privacy edges** — code provenance as certification (G5) and essence-without-source (G6) — where Strata's provenance machinery meets questions no current tool can answer.

### The three-run meta-arc

Across three runs, Strata's far-future resolved into a coherent shape:

1. **Understand** (runs 1–2): evidence, provenance, unknowns, calibration, ecology — the epistemic substrate.
2. **Remember** (run 1 D1, run 2 E2/E6): institutional memory, intent, self-model — the temporal substrate.
3. **Act** (run 3): proof-carrying change, origami folds, spec-drift detection — the hands, *if* the evidence is honest enough to bet on.

The arc suggests Strata's deepest potential is not any single capability but the **integration**: a system that understands code well enough to change it, remembers what it understood well enough to stay honest, and carries the evidence for every act. The forge only works because the scribe is trustworthy; the scribe only matters because the forge gives it stakes.

### What to keep in view

1. **The scribe/hands question is now unavoidable.** All three runs circle it; the user prompt broke the seal. The answer doesn't have to be binary — G1's pipeline (Strata proposes/evidences, partners execute, Strata verifies) preserves the boundary while gaining the capability.
2. **G2's fold catalog is the sleeper foundational pick.** It's the least flashy and the most load-bearing: every safe-change direction (G1, G4, future transplant/guild-health work) composes from fold-types. The "can a fold detect its own failure" experiment is cheap and decisive.
3. **G4's timing is real.** Spec-driven development is forming *now*; the drift-detection layer is being implicitly assumed by every SDD tool and explicitly provided by none. First-mover advantage exists but is perishable.
4. **G3's permaculture framing is free clarity.** Even if never operationalized, naming the design philosophy sharpens every subsequent decision — and the zone model may genuinely improve scheduling.
5. **The recursion deepens.** Run 3's meta-lesson: Strata's far-future isn't more capabilities — it's capabilities that *verify each other*. Change verified by evidence; evidence calibrated by measurement; memory validated by drift detection; the system auditing the system that audits the code.

### Handoff notes

- **What was done:** third full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-3.md`. Read-only inspection plus git state check (HEAD unchanged). Only `docs/` written; no code executed.
- **What was inspected:** all run-1/run-2 materials; repo confirmed unchanged since run 2.
- **What remains:** all six developed directions are proposals. Cheapest probes: H2 (fold self-detection), H6 (distillate leakage), H4 (spec-drift detection) — all testable on fixtures without new infrastructure.
- **Where to look:** run-1 report (epistemic infrastructure), run-2 report (organism/ecology), this report (forge/writing side); LT6 entity identity is the shared prerequisite for all writing-side directions.
- **Uncertainty:** the scribe-vs-hands strategic question is genuinely open (user prompt suggests openness but docs are silent); all market claims are inference; LT6 identity stability is the load-bearing unknown for every write-capable direction.

---

*Third exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness. This run's directions carry higher risk than runs 1–2 because they propose capabilities (change, generation, certification) the current architecture deliberately defers.*

**Last updated:** 2026-12-09
