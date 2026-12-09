# Project Dreaming, Run 7: The Unfulfillable Wishes — Strata for Real Developer Pain

**Date:** 2026-12-09
**Type:** Exploratory report (seventh run; not a roadmap, decision record, or commitment)
**Scope:** Deliberate return to reality — actual programmer/project needs that remain unfulfilled, with measured evidence that the needs are real and the solutions absent
**Relationship to runs 1–6:** [Run 1](project-dreaming-far-future-2026-12-09.md) = epistemic. [Run 2](project-dreaming-far-future-2026-12-09-run-2.md) = organism. [Run 3](project-dreaming-far-future-2026-12-09-run-3.md) = forge. [Run 4](project-dreaming-far-future-2026-12-09-run-4.md) = translator. [Run 5](project-dreaming-far-future-2026-12-09-run-5.md) = earth-systems. [Run 6](project-dreaming-far-future-2026-12-09-run-6.md) = civilization. Run 7 strips away the civilizational scale and asks the most grounded question yet: **what do developers actually suffer that no tool fixes?**

## 1. Executive summary

**The project's apparent core.** Unchanged: Strata is a software-understanding platform — typed provenance-carrying facts over six language frontends, build-model parsers, variants, analyses, concepts, and a v1 plugin runtime. Repo state unchanged since run 2 (HEAD `98af828`).

**The most important possibilities discovered.** Run 7's lens was deliberately mundane: not "what could Strata become" but "what do developers need that doesn't exist." The research found that the unfulfilled needs are not just felt — they're *measured*:

- **Estimation fails because information quality is poor — and that's fixable.** The ACM Computing Surveys SLR identifies "quality issues of available information" as the #1 documented cause of inaccurate software estimates; the planning fallacy is empirically confirmed; "no reliable methods" exist for debiasing expert judgment. Strata's semantic facts about true change scope could address the *information* problem directly — evidence-weighted estimates, not point guesses.
- **Semantic merge conflicts are real, rare, and currently undetectable.** Research confirms branches that merge cleanly textually but break semantically (contract changes, state-invariant violations); they're "rare in the wild, and even in retrospection, hard to find." Strata's fact-level diff IS the semantic merge — the detection layer that doesn't exist.
- **The AI-code review bottleneck is a measured enterprise crisis.** A longitudinal study found PR volume grew 3.1× while reviewers grew 1.5×; AI-authored PRs take ~20% longer to merge; substantive human reviews collapsed from 39% to 21% while silent approvals stayed ~50%. The proposed fix — "review by exception" — requires exactly what Strata provides: evidence about what actually needs human attention.
- **Change-impact analysis is documented as inadequate.** Dynamic CIA achieves only 38–56% precision/recall; static CIA is conservative to the point of uselessness; "you cannot know if you have found all possible behaviours." Strata's evidence-typed impact analysis could occupy the middle ground nobody does.

**The central opportunity or question.** Seven runs asked what Strata can become at increasing scales. Run 7 asks the opposite: what does Strata need to be to solve the problems developers actually have? The answer converging across all six directions: **Strata as the evidence layer for decisions developers currently make on vibes** — estimation, merge safety, review triage, regression fear, unknown unknowns. The unfulfillable wishes share a common shape: *"I need to know X before I act, and no tool can tell me."*

## 2. Project understanding

### What was inspected

- All materials from runs 1–6 plus this run's report.
- `git log`/`git status` — HEAD unchanged at `98af828`; only dreaming reports untracked.

### Project model (carried forward)

- **Observed:** Six frontends → canonical `SemanticFile`; cross-language call graphs, concept classification, semantic diff, variants, fact store with provenance/certainty; plugin runtime v1; `strata-entities/1` export; build-model parsers including compile_commands.json.
- **Documented:** "No universal IR" decision; LT5 boundary model; LT1 compiler-backed producers; LT11 interchange adapters; LT6 temporal identity proposed.
- **Inferred:** The substrate's fact model (typed, provenance-carrying, certainty-labeled) is exactly what's needed for evidence-based answers to questions currently answered by guessing — the through-line across all six directions.
- **Unknown:** Whether the project wants to be a decision-support tool vs. an understanding platform; whether runtime data integration is in scope; whether estimation/review-triage are adjacent markets or category errors.

### New assumption for this run

User asked for "closer to reality" and "programmer/project needs/wishes that seem unfulfillable" — this run treats developer pain as the primary lens, with civilizational ambition reserved for the framing. The test: does each direction solve a *measured* problem, or just a *felt* one?

## 3. Inspiration research

Four searches in domains focused on unfulfilled developer needs — all disjoint from runs 1–6's framing (though some topics appeared as mechanisms, not as the *need* they serve).

### 3.1 Software estimation — the documented failure

- **ACM Computing Surveys SLR** ("A Systematic Literature Review on Reasons and Approaches for Accurate Effort Estimations in Agile"): "quality issues of the available information" is the top documented cause of inaccurate estimation; consensus methods (planning poker) are "prone to inaccuracies"; few automated approaches exist; data leakage is a risk.
- **Planning fallacy research** (Information Systems Journal): outside-view reference information *mitigates but doesn't eliminate* time underestimation, scope overload, over-requirement; role perspective matters.
- **"What We Do and Don't Know about Software Development Effort Estimation"** (IEEE Software): expert judgment is "easily misled" by anchors; "no reliable methods have so far been found" for debiasing; loaded words ("small and simple project") bias estimates.
- **Jørgensen cost-uncertainty guidelines**: uncertainty assessments are "strongly biased towards over-confidence" — estimates are believed more accurate than they are.
- *Connection:* estimation fails at the *information* layer — estimators don't know the true scope, complexity, or dependency structure of the change. Strata's semantic facts provide exactly that information: the real blast radius, the true coupling, the historical velocity of similar changes.

### 3.2 Semantic merge conflicts — real, rare, undetectable

- **Comparing static analyses for semantic conflict detection** (2026, real GitHub dataset): textual merge tools "focus solely on source code differences, overlooking more complex semantic conflicts"; static semantic conflict example — one dev changes a method signature, another adds a call to the original version; "the merged code will compile with no warnings — even though it results in a broken build."
- **Symbolic execution for semantic merge conflicts** (VUB): defines merge-conflict-freedom constraints (CF-A, CF-B, CF-AB); "semantic merge conflicts are rare in the wild, and even in retrospection, hard to find using standard search mechanisms."
- **DELTAIMPACTFINDER** (ICSE): uses change-impact analysis to detect semantic merge conflicts via "delta-impact" — the difference in impact between origin and destination branches.
- **SAM** (JSS 2024): unit-test generation as partial specifications to detect unwanted behavior changes on merge.
- **Static analysis for dynamic semantic conflicts** (arXiv 2023): 99 experimental units; static analysis outperforms dynamic on F1/recall; dynamic semantic conflicts = "changes made by one developer affect a state element accessed by code changed by another, who assumed a state invariant that no longer holds."
- *Connection:* semantic merge conflicts exist, are rare (high value when caught), and are currently detected by heavyweight static analysis or test generation — not by the semantic understanding Strata already has. The fact-level diff across branches IS the semantic merge.

### 3.3 The AI-code review bottleneck — measured crisis

- **"AI Writes Faster Than Humans Can Review"** (arXiv 2607.01904, enterprise longitudinal study): AI-authored PRs grew to ~90% of total; PR volume grew 3.1× over baseline while reviewers grew only 1.5× (load per reviewer doubled); human review share fell 89%→68%; automated AI review rose 19%→84%; substantive human reviews fell 39%→21% while silent approvals stayed ~50%; AI-authored PRs take ~20% longer to merge and receive ~9% more comments.
- **"Level Up!"** (arXiv 2611.18939, N=24 interviews + N=2,590 survey at multinational company): "AI enables, necessitates, and complicates a shift in the human reviewer's role toward high-level concerns (design and intent)"; AI-assisted authoring increases PR size making them "harder or impossible to parse"; AI review usage alone "is not sufficient for solving AI-driven review challenges"; effective strategies: "pushing review burden upstream" and "prioritizing reviewer attention on the concerns that matter most."
- **"Review the Checks Instead of Code"** (arXiv 2612.01434): Bainbridge's automation irony — humans lose skills to intervene when automation fails; proposes "review by exception" where human review is required only for changes to specifications/verification mechanisms and out-of-class changes.
- **Trust-calibrated review** (ESEM 2026, JetBrains collab, N=17+43): trust-calibration is "the central challenge"; three-level workflow (overview → file-analysis → code snippet); 63% expect reduced review effort.
- *Connection:* the bottleneck is measured, the proposed fix (review-by-exception, trust-calibration, upstream burden) all require *evidence about what actually needs attention* — which is Strata's fact model. "Prioritizing reviewer attention on the concerns that matter most" is literally evidence-weighted triage.

### 3.4 Change-impact analysis — documented inadequacy

- **SWM paper** (arXiv 2610.04940, "Software World Models"): coding agents "may safely modify one repository while silently breaking downstream services"; "exhaustively running integration tests after every agent action is impractical"; static change-impact analysis "only identifies where a change may propagate" but not "whether a particular consumer actually breaks"; introduces "blast set" prediction.
- **Dynamic CIA accuracy study** (JSS 2015): "the most cost-effective dynamic impact analysis known is surprisingly inaccurate with an average precision of 38–50% and average recall of 50–56%."
- **Conservative static CIA** (SciTePress): "we are determined that there will be no false negatives" — but this means many false positives; "we can not tell our users that running the reduced set of tests will find any problems."
- **IMC model evaluation**: "some impacts are only identifiable in retrospective analysis"; predictive analysis can't evaluate impacts requiring change-intention knowledge.
- *Connection:* CIA is stuck between imprecise-dynamic (38-56% accurate) and over-conservative-static (useless precision). Strata's evidence-typed facts could occupy the middle: "this change touches N entities; M have test coverage; K have semantic invariants; the uncovered set is these 12 — here's the silent breakage surface."

## 4. Dreaming overview

### Lenses used (all grounded in developer pain)

1. **The estimation curse** — planning fallacy, anchor bias, information-quality failure; "how long will this take" as unfulfillable wish.
2. **The regression dread** — "will it still work"; silent breakage; coverage-that-lies; the gap between tested and breakable.
3. **The merge blind spot** — semantic conflicts that textual merge misses; "it compiled but it broke."
4. **The review bottleneck** — AI writes faster than humans review; trust calibration; review-by-exception; the triage problem.
5. **The unknown unknowns** — "I don't know what I don't know"; invisible load-bearing walls; undocumented dependencies.
6. **The runtime gap** — static analysis can't see execution; "show me what this does when it runs" without running it.
7. **The explanation burden** — translating code changes for non-technical stakeholders; sprint reviews; status meetings.
8. **The legacy dread** — touching old code; the psychological weight; "make this change small enough to be safe."
9. **The knowledge exit** — bus factor at semantic level; "what knowledge leaves when this person leaves."
10. **The AI-verification gap** — AI writes code; who verifies it? The new unfulfillable need.

### Range of possibilities

~40 ideas (ledger §10), including: *evidence-based estimation*, *estimate distributions not point guesses*, *semantic distance × blast radius × velocity*, *the silent breakage surface*, *uncovered-set reporting*, *semantic merge conflict detection*, *merge preview*, *contract-violation detection across branches*, *state-invariant merge checks*, *AI-code triage*, *review-by-exception triggers*, *trust-calibrated review*, *evidence-weighted attention prioritization*, *runtime-informed static semantics*, *production behavior profiles*, *spec-vs-runtime divergence detection*, *unknown-unknown discovery*, *invisible load-bearing walls*, *untested critical paths*, *undocumented dependency surfacing*, *doc-vs-reality diff*, *minimal sufficient diff*, *cost-of-ownership report*, *semantic bus factor*, *knowledge exit interview*, *reader-empathy prediction*, *abstraction fitness*, *de facto API surface*, *dependency right-sizing*, *essential/accidental/deferred complexity*, *definition-of-done as evidence*, *change preview*, *exemplar comparison*, *3am incident prediction*, *notes-to-future-self*, *semantic mutation testing*, *user-journey modeling*, *who-to-ask counterfactual*, *truthful progress report*, *estimation-anchor debiasing*, *the confused-future-reader simulator*, *coverage-that-lies detector*, *silent-approval detector*, *AI-slop detection*, *review-load balancing*, *blast-set prediction*, *the 20%-longer-merge tax*, *substantive-review collapse*, *automation irony*, *skill-atrophy detection*, *specification-as-quality-gate*, *planted-bug corpora*.

### Constraint suspension

Same protocol — but this run's constraint is *relevance*: every idea must connect to a documented developer need or measured failure, not just be interesting.

## 5. Developed possibilities

Six directions. All grounded in measured problems; mix of near-term feasible (merge conflicts, AI triage) and ambitious (runtime semantics, unknown unknowns).

### P1 — Evidence-Based Estimation (the planning fallacy, solved at the information layer)

**Concept.** Software estimation fails — this is documented, measured, and unsolved. The ACM SLR identifies "quality issues of available information" as the top cause; the planning fallacy is empirically confirmed; expert judgment is "easily misled" by anchors; "no reliable methods" exist for debiasing. The root cause isn't bad estimators — it's that estimators don't know the *true scope* of what they're estimating.

Strata's answer: **evidence-weighted estimate distributions, not point guesses**. For a proposed change, Strata computes the semantic facts that estimation actually needs: the true blast radius (which entities are affected), the semantic distance (how far the change reaches conceptually), the coupling density (how interconnected the affected region is), the historical velocity (how long did similar changes take in this codebase), the team familiarity (who has touched this region before), and the hidden-dependency surface (what the change *doesn't* obviously touch but might). The output isn't "2 weeks" — it's a distribution: "based on comparable changes in this subsystem, P50 = 8 days, P90 = 21 days, with these specific risk factors widening the tail."

**Connection.** Run-3's blast radius + run-5's SOC/criticality + run-6's shearing layers (volatility as estimation input) + the fact store's historical data. The estimation engine is the forge's inverse: instead of "prove this change safe," it's "quantify this change's cost."

**What would need to be true.** Historical change data (LT6 temporal identity); semantic-distance metric (run-4 I3's oracle); blast-radius computation (run-3); team-familiarity tracking (concept authorship); calibration against actual outcomes (the estimate must be tested against reality).

**Benefits/risks.** Benefits: addresses the #1 documented estimation failure (information quality); estimate *distributions* are more honest than point guesses; could reduce the planning fallacy by grounding estimates in evidence, not vibes; research contribution (nobody does semantic-level estimation). Risks: historical data may not exist for new projects; semantic distance is approximate; estimates could be over-trusted ("the tool says 8 days" becomes the new anchor); calibration requires outcome tracking that projects may not maintain.

**Stages.** (a) estimate-input fact schema (what facts does estimation need?); (b) semantic-distance metric (reuse I3's oracle); (c) historical-velocity baseline; (d) estimate-distribution prototype; (e) calibration against actual outcomes on fixture projects.

**Experiment.** Take 20 historical changes with known actual durations; compute Strata's estimate inputs; check whether the estimate distribution correlates with actual outcomes better than planning-poker-style guesses. If yes, evidence-based estimation has predictive power; if no, the information isn't sufficient.

**Speculation:** the need is documented; the mechanism (semantic facts → estimate distribution) is plausible; calibration is the hard part.

### P2 — The Silent Breakage Surface ("will it still work" with evidence)

**Concept.** Every developer knows the dread: you make a change, tests pass, you deploy, and something silently breaks that nobody tested. The unfulfillable wish: "tell me what could break that my tests don't cover." Coverage metrics lie — 80% coverage doesn't mean 80% of *behavior* is tested; it means 80% of *lines* were executed. The real question is: what's the gap between what's tested and what could break?

Strata's answer: **the silent breakage surface report**. For any change, Strata computes: which entities are affected (blast radius); which of those have test coverage (direct); which have semantic invariants (indirect — properties that must hold); which have neither (the silent breakage surface); and for each uncovered entity, what could go wrong ("this function's return type changed; 3 callers have no tests; if they assume non-null, they'll crash"). The output isn't "your tests are insufficient" — it's "here are the 12 specific places where silent breakage could occur, ranked by blast radius × untestedness."

**Connection.** Run-3's blast radius + run-5's SOC (criticality = likelihood of cascade) + the fact store's test-coverage facts + semantic invariants (properties that must hold). The silent breakage surface is the *complement* of coverage: not "what's tested" but "what could break that isn't."

**What would need to be true.** Test-coverage facts (which entities have tests — derivable from test file analysis); semantic-invariant detection (which properties must hold — partially derivable from types/contracts); blast-radius computation; untestedness ranking (blast radius × coverage gap).

**Benefits/risks.** Benefits: addresses the universal regression dread; "silent breakage surface" is a concrete, actionable artifact; complements coverage metrics (which lie) with semantic metrics (which don't); could prioritize test-writing ("write tests for these 12 first"). Risks: semantic-invariant detection is incomplete (not all invariants are explicit); "could break" is probabilistic, not certain; could create false confidence ("the surface is small" ≠ "nothing will break"); requires test-coverage facts that may not exist for all projects.

**Stages.** (a) test-coverage fact extraction; (b) semantic-invariant detection prototype; (c) silent-breakage-surface computation; (d) ranking by blast radius × untestedness; (e) `strata breakage` report.

**Experiment.** Take a fixture with known silent breakage (a change that passed tests but broke production); check whether Strata's breakage surface would have flagged the affected entities. If yes, the surface has predictive value; if no, the invariant detection needs improvement.

**Speculation:** the need is universal; the mechanism (blast radius × coverage gap × invariants) is plausible; invariant completeness is the hard part.

### P3 — Semantic Merge Conflict Detection (the git blind spot)

**Concept.** Git merge detects textual conflicts — overlapping line changes. It cannot detect *semantic* conflicts: branch A changes a function's contract (signature, return type, error semantics), branch B adds a call relying on the old contract; the merge is textually clean, compiles fine, and breaks at runtime. Research confirms this is real, rare (high value when caught), and currently detected only by heavyweight static analysis or test generation — not by semantic understanding.

Strata's answer: **the semantic merge preview**. Before merging, Strata diffs the *semantic* state of both branches: which contracts changed, which invariants were assumed, which entities were modified on both sides, which implicit dependencies exist. The output: "branch A modified the contract of `processOrder` (added a required parameter); branch B added 3 callers of `processOrder` assuming the old signature; these merge cleanly but will fail at runtime — here's the semantic conflict report." This is DELTAIMPACTFINDER's approach but with Strata's richer fact model — not just impact analysis, but *contract and invariant* analysis.

**Connection.** Run-4's semantic diff + run-3's blast radius + the fact store's contract/invariant facts + branch-aware analysis. The semantic merge is the fact-level diff applied to merge scenarios — Strata already has the machinery; it just needs to apply it across branches.

**What would need to be true.** Branch-aware fact extraction (analyze both branches' semantic state); contract-change detection (signature, return type, error semantics, pre/post conditions); implicit-dependency mapping (who relies on this contract without explicit reference); merge-conflict classification (static vs. dynamic semantic).

**Benefits/risks.** Benefits: catches the "it compiled but it broke" class of bugs before merge; rare-but-catastrophic (high value); complements textual merge (which is necessary but insufficient); could prevent entire classes of production incidents. Risks: semantic conflicts are rare — false positives could erode trust; contract-change detection is incomplete (not all contracts are explicit); requires analyzing both branches (computational cost); the "semantic merge" framing could overpromise (not all semantic conflicts are detectable statically).

**Stages.** (a) branch-aware fact extraction; (b) contract-change detection; (c) implicit-dependency mapping; (d) semantic-conflict classifier; (e) `strata merge-preview` report.

**Experiment.** Take the research dataset of known semantic merge conflicts (from the papers); test whether Strata's fact-diff approach detects them. If detection rate is comparable to static-analysis approaches but with better precision, the semantic merge is viable; if not, the fact model needs enrichment.

**Speculation:** the problem is documented; the mechanism (fact-diff across branches) is natural for Strata; the rarity means high value but also high precision requirements.

### P4 — AI-Code Triage / The Verification Layer (the measured review crisis)

**Concept.** The enterprise study is unambiguous: AI writes faster than humans can review; review load doubled; substantive reviews collapsed; AI PRs take 20% longer to merge. The proposed fix — "review by exception" — requires knowing *what actually needs human attention*. Strata's answer: **evidence-weighted triage for AI-generated code**.

For each AI-authored change, Strata generates a triage report: what the code actually does (semantic summary, not just diff); what its risks are (blast radius, novel patterns, deviations from codebase conventions); what a human *must* check (the entities where semantic confidence is low, the contracts that changed, the invariants that might be violated); and what can be auto-accepted (changes matching established patterns with high semantic confidence). The output isn't "approve/reject" — it's "here's what this code does, here's what could go wrong, here's what you should look at" — trust-calibrated, not trust-replacing.

**Connection.** Run-6 N1 (authorship provenance) + run-3 forge (verification) + run-5 behavioral surface (what code does) + the review-bottleneck research. The triage layer is the forge's review-side counterpart: instead of "prove this change safe," it's "tell the reviewer what to check."

**What would need to be true.** AI-authorship detection (run-6 N1); semantic diff for AI changes (exists); risk scoring (blast radius × novelty × confidence); convention-conformance checking (does this match codebase patterns?); triage-report generation.

**Benefits/risks.** Benefits: addresses the measured review crisis; "review by exception" becomes feasible (Strata identifies the exceptions); trust-calibration (reviewers know what they're trusting); could reduce the 20%-longer-merge tax; research contribution (nobody does semantic-level AI-code triage). Risks: triage could become a new bottleneck (if the report is too long); false confidence ("Strata says it's fine" becomes the new silent approval); AI-code detection is probabilistic; the "verification layer" framing could overpromise (Strata assists review, doesn't replace it).

**Stages.** (a) AI-authorship detection integration; (b) semantic-diff for AI changes; (c) risk-scoring prototype; (d) triage-report generation; (e) pilot with AI-heavy repo.

**Experiment.** Take 20 AI-authored PRs (trailer-marked) and 20 human-authored PRs; generate triage reports; have reviewers rate whether the reports correctly identified what needed attention. If triage reports reduce review time without increasing escape rate, the verification layer works.

**Speculation:** the crisis is measured; the mechanism (semantic facts → triage report) is plausible; the trust-calibration question is the hard part.

### P5 — Runtime-Informed Static Semantics (the static/dynamic gap)

**Concept.** Static analysis reads code; it can't see execution. The unfulfillable wish: "show me what this code actually does when it runs" without running it. The SWM paper names the problem: agents "may safely modify one repository while silently breaking downstream services" because local tests can't see cross-repo behavior. The deeper problem: even *within* a repo, static analysis can't tell you that a function is actually called 10K times/day with inputs in range R, or that its real-world behavior diverges from its spec in edge cases.

Strata's answer: **runtime-informed semantic profiles**. By correlating static semantic facts with runtime telemetry (logs, traces, metrics — where available), Strata builds *behavioral profiles*: "this function is called 10K times/day, 99% with inputs in range R, and its actual return values diverge from its documented spec in cases C." This isn't dynamic analysis (which requires running the code) — it's *static semantics enriched by observed behavior*. The blast-set prediction becomes grounded: "this change affects function F; F's production profile shows it's called by service S under conditions C; the change would alter behavior in case C." The unfulfillable wish becomes: "show me the production reality of this code, not just its static structure."

**Connection.** Run-5's SOC/criticality (production behavior as risk signal) + SWM blast-set prediction + observability integration + the fact store's runtime-fact potential. The runtime-informed profile is the missing link between "what the code says" and "what the code does."

**What would need to be true.** Runtime telemetry ingestion (logs, traces, metrics — new data sources); static-dynamic correlation (which static entities map to which runtime signals); behavioral-profile schema; divergence detection (spec vs. observed behavior); privacy framework for production data.

**Benefits/risks.** Benefits: bridges the static/dynamic gap that plagues all static analysis; blast-set prediction becomes grounded in production reality; could predict "this change is safe in tests but dangerous in production"; research contribution (nobody does semantic-level runtime-informed static analysis). Risks: runtime data may not exist or be accessible; privacy/legal issues with production telemetry; correlation between static entities and runtime signals is non-trivial; could create false confidence ("the profile says it's fine" based on incomplete telemetry).

**Stages.** (a) runtime-telemetry ingestion prototype; (b) static-dynamic correlation; (c) behavioral-profile schema; (d) divergence detection; (e) blast-set prediction with runtime grounding.

**Experiment.** Take a service with available telemetry; correlate static call-graph facts with runtime call frequencies; check whether the correlation is strong enough to predict blast sets. If yes, runtime-informed semantics is viable; if no, the correlation problem needs more work.

**Speculation:** the gap is documented; the mechanism (static facts + runtime telemetry) is plausible; the privacy/correlation challenges are significant.

### P6 — Unknown-Unknown Discovery ("I don't know what I don't know")

**Concept.** The deepest unfulfillable wish: you can't search for what you don't know exists. Every developer has experienced it — the bug that was hiding in plain sight, the dependency nobody knew was load-bearing, the undocumented coupling that causes the 3am page. Strata's answer: **unknown-unknown discovery** — anomaly detection over the semantic fabric that surfaces things nobody knows they don't know.

Concretely, the "unknown unknowns report" surfaces: **invisible load-bearing walls** — entities with no tests, no docs, no recent changes, but called by hundreds of others; **untested critical paths** — the paths through the system that carry the most traffic but have the least coverage; **undocumented dependencies** — couplings that exist in the code but not in any documentation; **zombie callers** — code that calls functions nobody knows are still used; **orphaned invariants** — assumptions that were true once but are no longer enforced. The output isn't "here are the problems" — it's "here are the things you didn't know you didn't know, ranked by how invisible × how load-bearing they are."

**Connection.** Run-5's dark matter (the unread 90%) + run-2's unknowns-as-results + anomaly detection over the semantic fabric + the fact store's comprehensive coverage. The unknown-unknowns report is the epistemic frontier made concrete — Strata's unique ability to see *patterns* across the whole system that no individual developer can hold in their head.

**What would need to be true.** Comprehensive fact coverage (which entities exist, how they're connected, what tests/docs they have); anomaly-detection heuristics (what patterns indicate "invisible load-bearing"); ranking by invisibility × load-bearingness; the humility to label these as *hypotheses*, not findings (Strata's certainty model fits — "this *might* be an unknown unknown").

**Benefits/risks.** Benefits: addresses the deepest cognitive limitation of software work; could prevent entire classes of "how did we not know about this" incidents; the "unknown unknowns report" is a uniquely Strata artifact; research contribution (nobody does semantic-level unknown-unknown discovery). Risks: anomaly detection produces false positives (everything looks suspicious to a pattern-matcher); "unknown unknowns" is by definition hard to validate (how do you test for what you don't know?); could create anxiety (the report might be overwhelming); requires comprehensive fact coverage that may not exist for all projects.

**Stages.** (a) fact-coverage audit (what do we know about every entity?); (b) anomaly-detection heuristics; (c) invisibility × load-bearingness ranking; (d) `strata unknowns` report; (e) validation against known "unknown unknowns" incidents.

**Experiment.** Take a project with a known "unknown unknown" incident (a surprise outage caused by an undocumented dependency); check whether Strata's anomaly detection would have flagged the dependency beforehand. If yes, the discovery has predictive value; if no, the heuristics need refinement.

**Speculation:** the need is universal and deep; the mechanism (anomaly detection over comprehensive facts) is plausible; validation is inherently difficult (you can't test for what you don't know you don't know).

## 6. Idea evolution

- **Run 1–6 seeds revisited:**
  - *Epistemic calibration (run 2)* → **Evidence-Based Estimation (P1)**: calibration asked "are stated confidences earned"; estimation asks "are estimates grounded in evidence." Same honesty principle, different domain.
  - *Semantic referee (run 1)* → **Silent Breakage Surface (P2) + Semantic Merge (P3)**: the referee judges changes; the breakage surface and merge preview are its pre-commit counterparts — "what could go wrong" before "did it go wrong."
  - *Blast radius (run 3)* → **All six directions**: blast radius is the common input — estimation needs it, breakage surface needs it, merge conflicts need it, AI triage needs it, runtime profiles need it, unknown unknowns need it. Run-3's analysis becomes run-7's foundation.
  - *Spec drift (run 3)* → **Doc-vs-reality diff (P2 variant)**: spec drift asked "does code match spec"; the doc-vs-reality diff asks "does documentation match code" — the inverse direction.
  - *Authorship provenance (run 6 N1)* → **AI-Code Triage (P4)**: provenance identifies AI code; triage tells reviewers what to check. The provenance layer feeds the verification layer.
  - *SOC/criticality (run 5 L6)* → **Runtime-Informed Semantics (P5) + 3am Prediction**: criticality predicted system-level failure; runtime profiles predict entity-level behavior; both use production data as signal.
  - *Dark matter (run 6 N6)* → **Unknown-Unknown Discovery (P6)**: dark matter surveyed unanalyzed code; unknown unknowns surface unanalyzed *relationships* — the dependencies and couplings nobody knows exist.
  - *Holobiont (run 5 L5)* → **Runtime-Informed Semantics (P5)**: the holobiont included services/data/community; runtime profiles include the *behavioral* dimension — what the system actually does, not just what it's connected to.
- **New combinations:**
  - Estimation research (information quality) × semantic facts × historical velocity → P1.
  - CIA inadequacy (38-56% dynamic, over-conservative static) × evidence-typed facts → P2.
  - Semantic merge research (rare, hard to find) × fact-level diff × branch analysis → P3.
  - AI review bottleneck (measured crisis) × review-by-exception × trust calibration → P4.
  - SWM blast-set prediction × observability × static-dynamic correlation → P5.
  - Anomaly detection × comprehensive facts × invisibility × load-bearingness → P6.
- **Set aside (seeds preserved):**
  - *Doc-vs-reality diff* — documentation truth verification; "this doc says X; code does X in 80% of cases"; concrete and useful; folded into P2's coverage analysis.
  - *Minimal sufficient diff* — "the smallest change that achieves the goal" as optimization target; interesting but overlaps origami (run 3).
  - *Cost-of-ownership report* — maintenance cost per feature/module; TCO for code; interesting but needs longitudinal data (LT6).
  - *Semantic bus factor* — "what knowledge leaves when this person leaves"; knowledge exit interview; touched run-2 succession; noted.
  - *Reader-empathy prediction* — "what will confuse the future reader"; the confused-future-reader simulator; evocative, thin mechanism; noted.
  - *Abstraction fitness/Goldilocks* — "is this abstraction earning its keep"; judgment-laden; noted.
  - *De facto API surface* — "your public API is used by 3, your private function by 50"; interesting but narrow; noted.
  - *Dependency right-sizing* — "you import lodash but use 3 functions"; useful but narrow; noted.
  - *Essential/accidental/deferred complexity* — debt vs. complexity classification; judgment-laden; noted.
  - *Definition-of-done as evidence* — "the target structure is achieved AND invariants hold AND old structure gone"; concrete but narrow; noted.
  - *Change preview* — shift-left blast radius; "see consequences before committing"; overlaps P2/P3; folded.
  - *Exemplar comparison* — "what good looks like in your neighborhood"; interesting but subjective; noted.
  - *3am incident prediction* — "top 5 things likely to page you tonight"; connects P5+P6; folded.
  - *Notes-to-future-self* — evidence-linked annotations; "I chose X because Z, verified by W"; connects run-2 intent layer; noted.
  - *Semantic mutation testing* — "does the test fail when meaning changes, not just lines"; upgrade to mutation testing; noted.
  - *User-journey modeling* — end-to-end experiences as first-class entities; connects run-5 behavioral surface; noted.
  - *Who-to-ask counterfactual* — "who would have asked if they were still here"; ghost expertise map; evocative; noted.
  - *Truthful progress report* — "of 47 features, 32 done, 8 partial, 7 not started"; sprint-review generator; concrete; noted.
  - *Estimation-anchor debiasing* — removing misleading info from estimation context; connects P1; folded.
  - *Coverage-that-lies detector* — "80% coverage ≠ 80% behavior tested"; P2's core insight; folded.
  - *Silent-approval detector* — "50% of reviews are approvals without comment"; review-quality metric; connects P4; noted.
  - *AI-slop detection* — identifying low-quality AI-generated code; connects P4; noted.
  - *Review-load balancing* — distributing review attention by risk; connects P4; folded.
  - *Blast-set prediction* — SWM's term for what P2/P5 predict; folded.
  - *The 20%-longer-merge tax* — measured AI-review cost; P4's motivation; folded.
  - *Substantive-review collapse* — measured review-quality decline; P4's motivation; folded.
  - *Automation irony* — Bainbridge: humans lose skills to intervene; P4's risk; folded.
  - *Skill-atrophy detection* — measuring whether reviewers can still catch what automation misses; noted.
  - *Specification-as-quality-gate* — specs as the review anchor; connects run-3 spec drift; noted.
  - *Planted-bug corpora* — evaluation methodology for detection tools; research method; noted.

## 7. Research and evidence

### What the research established

- **Estimation fails at the information layer — documented and measured.** ACM SLR: "quality issues of available information" is the top cause; planning fallacy empirically confirmed; outside-view mitigates but doesn't eliminate; expert judgment "easily misled"; "no reliable methods" for debiasing; uncertainty assessments over-confident. *Supports P1 — the problem is information quality, which semantic facts can address.*
- **Semantic merge conflicts are real, rare, and hard to detect.** Multiple research approaches (static analysis, symbolic execution, CIA-based, test-generation); "rare in the wild, and even in retrospection, hard to find"; static semantic conflict example (signature change + caller addition = clean merge, broken build); dynamic semantic conflict (state-invariant violation). *Supports P3 — the problem is documented, the detection gap is real, and Strata's fact-diff approach is natural.*
- **The AI-code review bottleneck is a measured enterprise crisis.** PR volume 3.1×, reviewers 1.5×, load per reviewer doubled; AI PRs ~90% of total; human review 89%→68%; automated review 19%→84%; substantive reviews 39%→21%; silent approvals ~50%; AI PRs take 20% longer; "review by exception" and "trust calibration" are the proposed fixes. *Supports P4 — the need is measured, the proposed solutions require evidence Strata provides.*
- **Change-impact analysis is documented as inadequate.** Dynamic CIA: 38-50% precision, 50-56% recall ("surprisingly inaccurate"); static CIA: conservative to uselessness (no false negatives, many false positives); "you cannot know if you have found all possible behaviours"; SWM blast-set prediction is the frontier. *Supports P2 — the middle ground (evidence-typed impact) is unoccupied.*

### What it did not establish

- Whether semantic facts provide *sufficient* information for accurate estimation (P1 — needs the experiment).
- Whether semantic-invariant detection is complete enough for breakage surfaces (P2 — invariants are often implicit).
- Whether fact-diff across branches catches semantic conflicts as well as heavyweight static analysis (P3 — needs the dataset test).
- Whether triage reports actually reduce review time without increasing escape rate (P4 — needs the pilot).
- Whether static-dynamic correlation is strong enough for runtime-informed profiles (P5 — needs telemetry).
- Whether anomaly detection can surface true unknown unknowns without drowning in false positives (P6 — validation is inherently hard).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations; estimation SLR findings; semantic-merge research results; AI-review bottleneck measurements; CIA accuracy studies.
- **Inference:** that semantic facts address the estimation information-quality problem; that fact-diff detects semantic conflicts; that triage reports reduce review burden; that evidence-typed impact occupies the CIA middle ground.
- **Speculation:** every developed direction beyond prototype; all claims about real-world effectiveness; the "unknown unknowns" discovery's practical value; market adoption.

## 8. Risks, tradeoffs, and open questions

### Technical

- **LT6 remains load-bearing.** P1 (historical velocity), P5 (runtime profiles), and P6 (longitudinal patterns) all need temporal identity; the keystone question from run 6 persists.
- **Semantic-invariant completeness.** P2's breakage surface depends on detecting invariants — but many invariants are implicit, undocumented, or emergent; the surface will be incomplete.
- **Fact-diff vs. heavyweight analysis.** P3's semantic merge may not match symbolic-execution or theorem-proving approaches for correctness; the trade-off is coverage vs. precision.
- **Triage-report quality.** P4's reports must be concise enough to use and accurate enough to trust; a bad triage report is worse than no report.
- **Runtime-correlation difficulty.** P5's static-dynamic mapping is non-trivial; telemetry may not exist or may not correlate cleanly with static entities.
- **Unknown-unknown validation.** P6's discoveries can't be validated against ground truth (you can't test for what you don't know); the false-positive rate could be overwhelming.

### Social / ethical / legal

- **Estimate over-trust.** P1's distributions could become the new anchor — "the tool says 8 days" replaces "my gut says 2 weeks"; the planning fallacy could reassert through the tool.
- **Breakage-surface false confidence.** P2's "here are the 12 places" could be read as "only these 12 places" — the surface is a lower bound, not a complete list.
- **Merge-conflict alert fatigue.** P3's rare-but-catastrophic detection could generate false positives that erode trust; the rarity means each false positive is costly.
- **Triage-report automation irony.** P4's triage could become the new silent approval — "Strata reviewed it" replaces "I reviewed it"; Bainbridge's warning applies.
- **Runtime-telemetry privacy.** P5's production data ingestion raises privacy/legal issues; behavioral profiles could reveal sensitive information.
- **Unknown-unknown anxiety.** P6's report could create anxiety without actionable guidance; "here are 47 things you didn't know" is overwhelming.

### Environmental

- **Analysis compute cost.** All six directions add compute; P5's runtime correlation and P6's anomaly detection are particularly expensive; the "green" note applies.

### Open questions run 7 adds

1. **Is Strata a decision-support tool or an understanding platform?** Runs 1–6 framed Strata as understanding infrastructure; run 7's directions are all *decision support* — estimation, merge safety, review triage. The question: does decision-support dilute the understanding mission, or is it the natural application?
2. **Does evidence-based estimation actually work?** The information-quality hypothesis is plausible but unproven; the calibration problem (estimates must be tested against outcomes) requires longitudinal data most projects don't maintain.
3. **Can semantic facts catch what heavyweight analysis misses?** P3's merge conflicts and P2's breakage surfaces depend on Strata's fact model being *richer* than static analysis — but is it? The fact model is broader (cross-language, multi-representation) but may be shallower (no path-sensitive analysis).
4. **Where does the verification layer end and the review layer begin?** P4's triage assists review; the question is whether Strata should *replace* parts of review (automation) or *augment* it (decision support) — the Bainbridge irony warns against the former.

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| Q1 | Estimate-input facts on 20 historical changes; correlate with actual durations | P1 | Medium | Whether evidence-based estimation has predictive power |
| Q2 | Silent-breakage surface on fixture with known silent breakage | P2 | Medium | Whether blast radius × coverage gap flags real risks |
| Q3 | Fact-diff across branches on research dataset of semantic merge conflicts | P3 | Medium | Whether semantic merge detection is viable |
| Q4 | Triage reports on 20 AI + 20 human PRs; reviewer rating of attention accuracy | P4 | Medium | Whether triage reduces review burden without escape rate increase |
| Q5 | Static-dynamic correlation on service with available telemetry | P5 | High | Whether runtime-informed profiles are feasible |
| Q6 | Anomaly detection on project with known "unknown unknown" incident | P6 | Medium | Whether unknown-unknown discovery has predictive value |
| Q7 | Semantic-invariant detection prototype: which properties must hold? | P2 | Medium | Whether invariants are detectable enough for breakage surfaces |
| Q8 | Doc-vs-reality diff: map doc claims to code facts on fixture | P2 variant | Low | Whether documentation truth verification is feasible |

**Dependencies:** LT6 temporal identity (P1, P5, P6); test-coverage facts (P2); branch-aware analysis (P3); AI-authorship detection (P4); runtime telemetry access (P5); comprehensive fact coverage (P6); semantic-invariant detection (P2); calibration/outcome tracking (P1).

## 10. Idea ledger (run 7)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Evidence-Based Estimation | Estimate distributions from semantic facts, not point guesses | Estimation research + semantic facts | **Developed (P1)** |
| 2 | Estimate Distributions | P50/P90 ranges with risk-factor tails | P1 + calibration | Combined → P1 |
| 3 | Semantic Distance × Blast Radius × Velocity | The estimation formula | P1 + run-3/4 | Combined → P1 |
| 4 | Silent Breakage Surface | Gap between tested and breakable; uncovered-set report | CIA inadequacy + coverage-that-lies | **Developed (P2)** |
| 5 | Uncovered-Set Reporting | "These 12 entities could silently break" | P2 + blast radius | Combined → P2 |
| 6 | Semantic Invariant Detection | Which properties must hold | P2 + formal methods | Evolving — P2 prerequisite |
| 7 | Semantic Merge Conflict Detection | Fact-diff across branches for contract/invariant violations | Merge research + fact diff | **Developed (P3)** |
| 8 | Merge Preview | Pre-merge semantic conflict report | P3 + git workflow | Combined → P3 |
| 9 | Contract-Violation Detection | Signature/return/error-semantics changes across branches | P3 + API analysis | Combined → P3 |
| 10 | State-Invariant Merge Checks | Dynamic semantic conflicts via invariant violation | P3 + research | Combined → P3 |
| 11 | AI-Code Triage | Evidence-weighted review assistance for AI changes | Review bottleneck + run-6 N1 | **Developed (P4)** |
| 12 | Review-by-Exception Triggers | What must a human check vs. what can be auto-accepted | P4 + Bainbridge | Combined → P4 |
| 13 | Trust-Calibrated Review | Reviewers know what they're trusting | P4 + ESEM study | Combined → P4 |
| 14 | Evidence-Weighted Attention | Prioritize reviewer attention by risk | P4 + "Level Up!" | Combined → P4 |
| 15 | Runtime-Informed Static Semantics | Static facts enriched by observed production behavior | SWM + observability | **Developed (P5)** |
| 16 | Production Behavior Profiles | "Called 10K times/day, inputs in range R, diverges in cases C" | P5 + telemetry | Combined → P5 |
| 17 | Spec-vs-Runtime Divergence | Documented behavior vs. observed behavior | P5 + formal methods | Combined → P5 |
| 18 | Unknown-Unknown Discovery | Anomaly detection surfacing invisible load-bearing walls | Deep cognitive need + anomaly detection | **Developed (P6)** |
| 19 | Invisible Load-Bearing Walls | No tests/docs/changes but called by hundreds | P6 + dependency analysis | Combined → P6 |
| 20 | Untested Critical Paths | Highest-traffic paths with least coverage | P6 + coverage analysis | Combined → P6 |
| 21 | Undocumented Dependencies | Couplings existing in code but not docs | P6 + doc analysis | Combined → P6 |
| 22 | Zombie Callers | Code calling functions nobody knows are used | P6 + call graph | Combined → P6 |
| 23 | Orphaned Invariants | Assumptions true once, no longer enforced | P6 + invariant detection | Combined → P6 |
| 24 | Doc-vs-Reality Diff | "Doc says X; code does X in 80% of cases" | Spec drift inverse + P2 | Evolving — P2 variant |
| 25 | Minimal Sufficient Diff | Smallest change achieving the goal | Origami + optimization | Set aside — overlaps run-3 |
| 26 | Cost-of-Ownership Report | Maintenance cost per feature/module | TCO + LT6 | Set aside — needs longitudinal data |
| 27 | Semantic Bus Factor | "What knowledge leaves when this person leaves" | Succession + run-2 | Set aside — touched |
| 28 | Reader-Empathy Prediction | "What will confuse the future reader" | UX + code comprehension | Set aside — thin mechanism |
| 29 | Abstraction Fitness | "Is this abstraction earning its keep" | Design judgment | Set aside — subjective |
| 30 | De Facto API Surface | "Public API used by 3, private function by 50" | API analysis | Set aside — narrow |
| 31 | Dependency Right-Sizing | "You import lodash but use 3 functions" | Dependency hygiene | Set aside — narrow |
| 32 | Essential/Accidental/Deferred Complexity | Debt vs. complexity classification | Brooks + debt | Set aside — judgment-laden |
| 33 | Definition-of-Done as Evidence | "Target structure achieved AND invariants hold AND old gone" | Process + P2 | Set aside — narrow |
| 34 | Change Preview | Shift-left blast radius; see consequences before committing | P2/P3 + shift-left | Combined → P2/P3 |
| 35 | Exemplar Comparison | "What good looks like in your neighborhood" | Benchmarking | Set aside — subjective |
| 36 | 3am Incident Prediction | "Top 5 things likely to page you tonight" | On-call + P5/P6 | Combined → P5/P6 |
| 37 | Notes-to-Future-Self | Evidence-linked annotations: "I chose X because Z, verified by W" | Intent layer + provenance | Evolving — run-2 connection |
| 38 | Semantic Mutation Testing | "Does the test fail when meaning changes, not just lines" | Mutation testing upgrade | Evolving — noted |
| 39 | User-Journey Modeling | End-to-end experiences as first-class entities | Behavioral surface + UX | Evolving — run-5 connection |
| 40 | Who-to-Ask Counterfactual | "Who would have asked if they were still here" | Expertise routing + ghost | Set aside — evocative |
| 41 | Truthful Progress Report | "Of 47 features, 32 done, 8 partial, 7 not started" | Sprint review + facts | Evolving — concrete |
| 42 | Estimation-Anchor Debiasing | Removing misleading info from estimation context | P1 + debiasing research | Combined → P1 |
| 43 | Coverage-that-Lies Detector | "80% coverage ≠ 80% behavior tested" | P2 core insight | Combined → P2 |
| 44 | Silent-Approval Detector | "50% of reviews are approvals without comment" | Review quality + P4 | Evolving — noted |
| 45 | AI-Slop Detection | Identifying low-quality AI-generated code | P4 + quality | Evolving — noted |
| 46 | Review-Load Balancing | Distributing review attention by risk | P4 + operations | Combined → P4 |
| 47 | Blast-Set Prediction | SWM's term for what P2/P5 predict | SWM paper | Combined → P2/P5 |
| 48 | The 20%-Longer-Merge Tax | Measured AI-review cost | Review bottleneck | Combined → P4 |
| 49 | Substantive-Review Collapse | Measured review-quality decline | Review bottleneck | Combined → P4 |
| 50 | Automation Irony | Bainbridge: humans lose skills to intervene | Automation research | Combined → P4 risk |
| 51 | Skill-Atrophy Detection | Measuring whether reviewers can still catch what automation misses | P4 + Bainbridge | Evolving — noted |
| 52 | Specification-as-Quality-Gate | Specs as the review anchor | Spec drift + review | Evolving — run-3 connection |
| 53 | Planted-Bug Corpora | Evaluation methodology for detection tools | Research method | Evolving — noted |

## 11. Closing synthesis

### What run 7 adds to the seven-run arc

Runs 1–6 scaled outward: epistemic → organism → craft → translation → earth-systems → civilization. Run 7 scaled *inward*: from civilizational ambition to the developer's daily pain. The discovery: **the unfulfillable wishes are not vague aspirations — they're documented failures with measured evidence**. Estimation fails because information quality is poor (fixable). Semantic merges break silently (detectable). AI review collapses under volume (triage-able). Impact analysis is 38-56% accurate (improvable). Unknown unknowns hide in plain sight (discoverable).

The six directions share a common shape: **Strata as the evidence layer for decisions developers currently make on vibes**. Estimation, merge safety, review triage, regression fear, unknown unknowns — all are questions of "I need to know X before I act, and no tool can tell me." Strata's fact model is the missing information layer.

### The seven-run meta-arc

Across seven runs, Strata's far-future resolved into a complete shape — and run 7 revealed that the "far future" was never far at all:

1. **Understand** (run 1): evidence, provenance, unknowns, calibration.
2. **Remember** (run 2): memory, intent, self-model, ecology.
3. **Act** (run 3): proof-carrying change, folds, spec-drift.
4. **Become** (run 4): translate, gloss, revive.
5. **Read the Earth** (run 5): sediment, fire, behavior, body, criticality.
6. **Read the Civilization** (run 6): machine minds, deep time, regulated infrastructure, dark matter.
7. **Serve the Developer** (run 7): estimation, merge safety, review triage, breakage surfaces, unknown unknowns — the daily pain made evidence-based.

The arc suggests Strata's deepest potential is not civilizational infrastructure (run 6's framing) but **decision infrastructure** — the evidence layer that makes software work *knowable* before it's *done*. The civilizational framings were generative but distant; run 7's framings are immediate, measured, and solvable. The "far future" was always the near future wearing a costume.

### What to keep in view

1. **P4 (AI-Code Triage) is the most urgent.** The review bottleneck is *happening now* — measured, growing, and worsening. Strata's verification layer isn't a far-future dream; it's a response to a crisis that's already here. The "review by exception" proposal needs exactly what Strata provides.
2. **P3 (Semantic Merge) is the most elegant.** The fact-level diff across branches is a natural extension of existing machinery; the problem is documented; the detection gap is real; the rarity means high value. The cheapest high-impact direction in run 7.
3. **P1 (Estimation) is the most foundational.** If evidence-based estimation works, it validates the entire "semantic facts → better decisions" thesis; if it doesn't, it reveals the limits of semantic information for judgment-laden tasks. The calibration experiment decides.
4. **P2 (Breakage Surface) is the most universally needed.** Every developer fears silent breakage; the coverage-that-lies insight is universally true; the "uncovered set" report is actionable. The semantic-invariant detection is the hard part.
5. **P6 (Unknown Unknowns) is the most philosophically deep.** "I don't know what I don't know" is the fundamental limit of software work; Strata's comprehensive facts could surface what no individual can hold in their head. The validation problem is inherent — but the value when it works is incalculable.
6. **The decision-support vs. understanding question is now central.** Runs 1–6 framed Strata as understanding infrastructure; run 7's directions are all decision support. The question isn't which is better — it's whether they're the same thing. Understanding *is* decision support when the decision is "what do I do next?"

### Handoff notes

- **What was done:** seventh full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-7.md`. Read-only inspection plus git state check (HEAD unchanged). Only `docs/` written; no code executed.
- **What was inspected:** all run-1/2/3/4/5/6 materials; repo confirmed unchanged since run 2.
- **What remains:** all six developed directions are proposals. Cheapest probes: Q3 (merge-conflict dataset test), Q8 (doc-vs-reality diff), Q7 (invariant detection) — all testable on fixtures without new infrastructure.
- **Where to look:** run-1 (epistemic), run-2 (organism), run-3 (forge), run-4 (translator), run-5 (earth-systems), run-6 (civilization), this report (developer pain); `decisions/` for LT6 status; the blast-radius and semantic-diff docs for P2/P3 prerequisites.
- **Uncertainty:** whether semantic facts provide sufficient estimation information; whether invariant detection is complete enough; whether triage reports reduce review burden; whether runtime correlation is feasible; whether unknown-unknown discovery produces actionable results vs. anxiety.

---

*Seventh exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness. This run's directions carry the lowest *strategic* risk of all seven — they're grounded in measured problems with documented evidence — but the highest *execution* risk, because solving real developer pain is harder than imagining civilizational infrastructure.*

**Last updated:** 2026-12-09
