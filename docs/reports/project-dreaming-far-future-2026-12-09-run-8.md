# Project Dreaming, Run 8: The Needs You Don't Know You Have — Strata for Latent Developer Pain

**Date:** 2026-12-09
**Type:** Exploratory report (eighth run; not a roadmap, decision record, or commitment)
**Scope:** Deliberate hunt for *overlooked* needs — developer/project wishes that are unfulfillable *and* unarticulated; things developers suffer but don't know they need
**Relationship to runs 1–7:** [Run 1](project-dreaming-far-future-2026-12-09.md) = epistemic. [Run 2](project-dreaming-far-future-2026-12-09-run-2.md) = organism. [Run 3](project-dreaming-far-future-2026-12-09-run-3.md) = forge. [Run 4](project-dreaming-far-future-2026-12-09-run-4.md) = translator. [Run 5](project-dreaming-far-future-2026-12-09-run-5.md) = earth-systems. [Run 6](project-dreaming-far-future-2026-12-09-run-6.md) = civilization. [Run 7](project-dreaming-far-future-2026-12-09-run-7.md) = stated developer pain (estimation, merge, review, breakage). Run 8 asks the harder question: **what do developers need but not know they need?**

## 1. Executive summary

**The project's apparent core.** Unchanged: Strata is a software-understanding platform — typed provenance-carrying facts over six language frontends, build-model parsers, variants, analyses, concepts, and a v1 plugin runtime. Repo state unchanged since run 2 (HEAD `98af828`).

**The most important possibilities discovered.** Run 7 found *stated* pains (estimation, merge safety, review bottleneck). Run 8 hunts *latent* pains — needs developers suffer but don't articulate because they've normalized them, don't know they exist, or can't imagine a solution. The research found that the latent needs are documented in adjacent fields:

- **The illusion of understanding is empirically real.** "Atoms of confusion" research shows developers systematically misunderstand small code patterns; "correct hand-evaluations do not imply understanding"; comparative comprehension studies show developers "overestimate whether behavior is equivalent." The mental-model-vs-reality gap is measurable — and invisible until it causes a bug.
- **Test rot has three documented forms, all undetected.** Rotten green tests (assertions never execute — DrTest found 294 in Pharo, Google Test found 183 in LLVM), test-stale (pass but validate outdated behavior — hardest type, F1 ~36%), and fault-enforcing tests (LLM-generated tests that preserve bugs — 8-17%, persist 83-91%). Coverage metrics can't catch any of them.
- **Hidden coupling is documented as a production crisis.** "You are not paying for integration; you are paying compounding interest on a protocol that never admitted it was a protocol." Implicit contracts, tribal-knowledge dependencies, and behavioral couplings cause incidents that "look random" — because the coupling was invisible.
- **Attention residue is documented cognitive science.** Developers switch tasks ~13×/hour, spend ~6 min/task; attention residue persists after switching; "ready-to-resume" plans mitigate it. The cost is real but unmeasured — and Strata's semantic model could provide the "ready-to-resume" context nobody has.

**The central opportunity or question.** Seven runs asked what Strata can become; run 7 asked what developers need; run 8 asks what developers need *without knowing it*. The latent needs share a common shape: **the gap between what a developer believes and what is true** — mental model vs. reality, test intent vs. test behavior, assumed coupling vs. actual coupling, remembered context vs. actual state. Strata's evidence-first facts could make these gaps *visible* — not by telling developers what to think, but by showing them where their model diverges from reality.

## 2. Project understanding

### What was inspected

- All materials from runs 1–7 plus this run's report.
- `git log`/`git status` — HEAD unchanged at `98af828`; only dreaming reports untracked.

### Project model (carried forward)

- **Observed:** Six frontends → canonical `SemanticFile`; cross-language call graphs, concept classification, semantic diff, variants, fact store with provenance/certainty; plugin runtime v1; `strata-entities/1` export; build-model parsers including compile_commands.json.
- **Documented:** "No universal IR" decision; LT5 boundary model; LT1 compiler-backed producers; LT11 interchange adapters; LT6 temporal identity proposed.
- **Inferred:** The substrate's comprehensive fact coverage (entities, relations, provenance, certainty) is what makes *latent* need detection possible — you can't surface what you don't know you don't know without seeing the whole system.
- **Unknown:** Whether Strata can model developer mental states (the "what they think" side of model-reality divergence); whether behavioral-coupling detection is feasible from static facts alone; whether attention-debt tracking is in scope or a category error.

### New assumption for this run

User asked for "things they themselves don't know they need/wish for" — this run treats *latent* needs as the primary lens. The test: does each direction surface a need developers don't articulate, or just solve a problem they already know they have?

## 3. Inspiration research

Four searches in domains focused on latent/overlooked developer needs — mental models, test rot, hidden coupling, attention costs. All disjoint from run 7's stated-pain framing.

### 3.1 The illusion of understanding — mental models vs. reality

- **"Synthesizing research on programmers' mental models"** (Information & Software Technology, 2023 SLR): mental models "represent their knowledge and understanding of programs"; they "guide programmers' work and influence their task performance"; the research field "faces many challenges" and is understudied.
- **"Atoms of confusion"** (NYU, FSE 2020): "correct hand-evaluations do not imply understanding, and incorrect evaluations not misunderstanding" — developers systematically misunderstand small code patterns; atoms of confusion are empirically validated confusion-inducing patterns present in large popular projects AND style guides.
- **"Understanding misunderstandings in source code"** (FSE 2017): "Humans often mistake the meaning of source code, and so misjudge a program's true behavior"; atoms of confusion "can lead to significant runtime errors."
- **"Source Code Comprehension"** (arXiv 2023): comprehension = "inferring the meaning of source code"; degree of accomplishment = mental model vs. external reality; three dimensions: what code does, what it should do, author intent.
- **"Comparative comprehension"** (NSF): developers "overestimated whether behavior is equivalent in many cases" — systematic errors in judging behavioral equivalence.
- *Connection:* the mental-model-vs-reality gap is documented, measurable, and invisible. Strata could provide divergence reports — but the hard part is modeling the *developer's* mental model (what they think), not just the code's reality (what is).

### 3.2 Test rot — three documented forms, all undetected

- **TEBench** (arXiv 2026, first project-level test-evolution benchmark): three evolution types — Test-Breaking (fail), Test-Stale (pass but no longer validate updated behavior — hardest, F1 ~36%), Test-Missing (new tests needed); all agents converge on 45.7–49.4% F1; "reactive execute-fail-fix loop succeeds for breaking tests but structurally cannot address stale or missing tests."
- **"Rotten Green Tests"** (Empirical Software Engineering, 2021): tests that pass because assertions aren't executed; present in Java, Pharo, Python mature projects; "give developers false confidence that the code is valid when it may not have been tested at all."
- **"Rotten Green Tests in Google Test"** (ICSE 2023): Google Test enhanced to detect rotten green tests; found 183 rotten assertions in LLVM; "a test that looks like it does something useful, but in fact does not."
- **DrTest** (ICSE 2019): 294 rotten tests in Pharo ecosystem, "sleeping for at least 5 years."
- **"Risks of LLM-generated tests"** (arXiv 2026): fault-enforcing tests (8–17% of LLM-generated) assert faulty behavior and persist (83–91% still relevant after commits); developer tests detect only 14–30% of them; "generated tests may encode and preserve incorrect behavior."
- *Connection:* test rot is multi-faceted and undetected by coverage metrics. Strata could detect all three forms at the semantic level — does this test's *intent* match the code's *actual behavior*?

### 3.3 Hidden coupling — the invisible protocols

- **"The Cost of Hidden Coupling"** (Quick Brown Fox): "you are not paying for integration; you are paying compounding interest on a protocol that never admitted it was a protocol"; shared tables as undocumented APIs; "the table was shared; the protocol was tribal; the interest came due on a Thursday."
- **"Hidden Coupling"** (DevX): "rarely shows up in architecture diagrams; shows up in incident timelines, delayed releases, migration pain"; "one team's deploy window becomes another team's outage risk."
- **"The cost of hidden dependencies"** (Raideria): "dependencies that live only in people's heads become change risk"; "the system works — until the person who remembers the dependency is unavailable."
- **"Dependency Illusion"** (RB Consulting): "false confidence that operational dependencies are known"; "vendors and key employees hold undocumented dependency knowledge."
- **"Integration contracts are implicit"** (thehardparts.dev): "if the contract only lives in working code and tribal memory, it is not stable enough."
- *Connection:* hidden coupling is documented as a production crisis — implicit contracts, tribal-knowledge dependencies, behavioral couplings that cause "random" incidents. Strata could detect behavioral coupling beyond static structure — the "invisible threads" report.

### 3.4 Attention residue — the cognitive cost nobody measures

- **"Developers' Diverging Perceptions of Productivity"** (Springer): developers switch tasks ~13×/hour, spend ~6 min/task; 20 seconds–2 minutes per activity; high fragmentation; cost varies by interruption type.
- **"Multitasking Across Industry Projects"** (ICSEW 2020): industry developers multitask as much as OSS; "short context change <3 min didn't impact; more than that brings feeling of leaving previous tasks behind; proportional to context switched."
- **"Attention residue"** (Leroy, Organizational Behavior and Human Decision Processes): "people need to stop thinking about one task to fully transition"; "difficult to transition attention away from unfinished task"; "time pressure while finishing prior task is needed to disengage."
- **"Tasks Interrupted"** (Organization Science): "ready-to-resume plan mitigates attention residue"; anticipating time pressure causes residue.
- **"Activities, Switches and Perceived Productivity"** (Meyer & Zimmermann): developers remain in activity 0.3–2.0 minutes before switching; productivity is personal.
- *Connection:* attention residue is documented cognitive science — switching costs are real, residue persists, "ready-to-resume" plans help. Strata could provide semantic "ready-to-resume" context — the interruption-proof developer.

## 4. Dreaming overview

### Lenses used (all hunting latent needs)

1. **The illusion of understanding** — mental model vs. reality; "you're wrong about your own codebase"; the gap you can't see.
2. **The zombie test** — tests that pass but test nothing/wrong thing/outdated behavior; coverage-that-lies at the semantic level.
3. **The hidden coupling** — implicit contracts, tribal-knowledge dependencies, behavioral couplings; "the protocol that never admitted it was a protocol."
4. **The workaround that forgot why** — defensive code that outlived its reason; workaround archaeology.
5. **The business rule in the code** — implicit organizational policy encoded but undocumented; business-logic archaeology.
6. **The attention debt** — cognitive costs of fragmented work; context-switching residue; the unmeasured tax.
7. **The comment that lies** — documentation drift at the finest grain; comment-code divergence.
8. **The config that matters** — environment variables and flags that silently change behavior; config-criticality.
9. **The edge case you don't know exists** — boundary conditions nobody tested; edge-case surfaces.
10. **The deprecated thing you still need** — deprecated-but-load-bearing; the cleanup that can't happen.
11. **The assumption that lied** — security assumptions, type guarantees, resource assumptions that are false.
12. **The question you didn't know to ask** — the unknown unknowns at the *question* level, not just the *fact* level.

### Range of possibilities

~42 ideas (ledger §10), including: *illusion-of-understanding detector*, *mental-model divergence report*, *model-reality diff*, *zombie test detector*, *rotten-green-test finder*, *test-stale identifier*, *fault-enforcing test detector*, *hidden coupling detector*, *implicit protocol extractor*, *tribal-knowledge dependency mapper*, *behavioral coupling analysis*, *workaround archaeologist*, *defensive-code provenance*, *obsolete-workaround detector*, *implicit business rules extractor*, *business-logic archaeologist*, *undocumented policy recovery*, *attention debt tracker*, *context-switch cost meter*, *ready-to-resume engine*, *semantic bookmark*, *interruption-proof developer*, *comment-code divergence detector*, *config-criticality mapper*, *scalability cliff detector*, *security-assumption verifier*, *edge-case surface mapper*, *deprecated-but-critical finder*, *happy-path bias detector*, *implicit protocol detector*, *temporal coupling detector*, *resource assumption checker*, *error-handling anti-pattern detector*, *observability gap finder*, *type-semantics divergence detector*, *concurrency hazard detector*, *migration completeness checker*, *feature-flag permanence tracker*, *cognitive load meter*, *flow-state protector*, *meeting-to-code drift tracker*, *decision-to-implementation decay*, *personal knowledge decay tracker*, *expertise illusion detector*, *coordination tax reducer*, *semantic work-in-progress awareness*, *bus-factor you don't know you have*, *dependency you don't know you have*, *the forgotten-you problem*, *the 3am-you problem*, *reviewer-state model*, *sprint-ghost problem*, *documentation-that-lies detector*, *assumption-that-lied detector*, *invariant-that-drifted detector*, *contract-that-changed-silently detector*, *behavior-that-shifted detector*, *meaning-that-decayed detector*, *question-you-didn't-know-to-ask detector*, *answer-you-needed-but-didn't-get detector*, *tool-that-misled-you detector*, *metric-that-lied detector*, *dashboard-that-hid-the-fire detector*.

### Constraint suspension

Same protocol — but this run's constraint is *latency*: every idea must surface a need developers don't articulate, not just solve a problem they already know they have.

## 5. Developed possibilities

Six directions. All target *latent* needs — things developers suffer but don't name. Mix of profound (illusion of understanding) and concrete (zombie tests, hidden coupling).

### S1 — The Illusion of Understanding Detector (the deepest latent need)

**Concept.** The most profound overlooked need: **developers systematically misunderstand their own codebases, and they don't know it.** The research is unambiguous — "atoms of confusion" are empirically validated patterns that cause misunderstanding; "correct hand-evaluations do not imply understanding"; developers "overestimate whether behavior is equivalent"; mental models "guide work and influence performance" but are rarely examined for accuracy.

The gap: a developer believes function F handles null safely (or that two code paths are equivalent, or that a migration is complete) — and they're wrong, but they don't know they're wrong. The bug isn't in the code; it's in the *mental model*. And you can't fix a mental model you don't know is wrong.

Strata's answer: **model-reality divergence reports**. Not "here's what the code does" (which they could look up) but "here's where your mental model diverges from reality." How does Strata know the mental model? Via the developer's *behavioral traces*: their queries ("how does auth work?" — reveals what they think auth does), their edits ("they changed X assuming Y"), their comments ("// this handles null" — reveals their belief), their review comments ("this looks wrong because Z" — reveals their model). The output: "you believe function F returns non-null; it can return null in 3 paths; you believe services A and B are independent; they share state via table T; you believe the migration is complete; 12% of records still have the old format."

**Connection.** Run-2's intent layer (what developers *intend*) + run-7's P6 unknown unknowns (what nobody knows) + the comprehension research (mental models are measurable) + behavioral traces (queries, edits, comments as model evidence). The illusion detector is the *subjective* counterpart to Strata's *objective* facts — the first tool that compares what you think with what is.

**What would need to be true.** Mental-model inference from behavioral traces (queries, edits, comments — partially feasible); model-reality diff computation (compare inferred beliefs vs. semantic facts); divergence classification (harmless misconception vs. dangerous misunderstanding); the humility to label inferences as *hypotheses* about mental state, not facts about code.

**Benefits/risks.** Benefits: addresses the deepest cognitive limitation of software work — the gap between belief and reality; could prevent entire classes of "how did I not know this" bugs; the "you're wrong about your own codebase" report is uniquely valuable; research contribution (nobody does mental-model-vs-reality divergence detection). Risks: mental-model inference is speculative (we're guessing what they think); false positives could damage trust ("the tool says I'm wrong" is confrontational); privacy concerns (analyzing developer behavior); the "illusion detector" framing could be perceived as surveillance.

**Stages.** (a) behavioral-trace collection (queries, edits, comments — opt-in); (b) mental-model inference prototype; (c) model-reality diff computation; (d) divergence classification; (e) `strata illusion` report (opt-in, private).

**Experiment.** Take a developer's query/edit history on a codebase; manually infer their mental model; compare with Strata's semantic facts; check whether divergences are real and actionable. If the inference is too speculative, the direction needs a different evidence source (e.g., explicit "what do you think this does?" prompts).

**Speculation:** the need is documented; the mechanism (behavioral-trace → mental-model inference) is ambitious; the privacy/trust challenges are significant.

### S2 — The Zombie Test Detector (coverage-that-lies, made concrete)

**Concept.** Tests that pass but test nothing — or test the wrong thing — or validate outdated behavior. Three documented forms: **rotten green tests** (assertions never execute — DrTest found 294 in Pharo, Google Test found 183 in LLVM), **test-stale** (pass but validate outdated behavior — TEBench's hardest type, F1 ~36%), and **fault-enforcing tests** (LLM-generated tests that preserve bugs — 8-17%, persist 83-91%). Coverage metrics can't catch any of them — they measure *execution*, not *semantic validity*.

Strata's answer: **semantic test-validity analysis**. For each test, Strata computes: what behavior does this test *claim* to verify (from its name, assertions, structure); what behavior does the code *actually* exhibit (from semantic facts); do they match? The output: "this test claims to verify order-total calculation; it exercises the function but never asserts on the total; this test was written for the old API; the code now uses a different path; this LLM-generated test asserts the buggy behavior as correct." The "zombie test" report — tests that are alive (they run, they pass) but dead (they test nothing meaningful).

**Connection.** Run-7's P2 breakage surface (the coverage gap) + the test-rot research (three documented forms) + semantic diff (test intent vs. code behavior) + the fact store's test-coverage facts. The zombie detector is the *semantic* version of coverage — not "was this line executed" but "was this behavior verified."

**What would need to be true.** Test-intent extraction (what does this test claim to verify — from name, assertions, structure); test-behavior mapping (what does this test actually exercise — from call graph); semantic-validity checking (does exercised behavior match claimed intent); rotten-green detection (are assertions actually executed — partially dynamic); fault-enforcing detection (does the test assert buggy behavior — needs bug knowledge).

**Benefits/risks.** Benefits: addresses a documented, multi-faceted test-quality crisis; "zombie test" is a concrete, actionable artifact; could prevent "we have 80% coverage but half the tests are zombies" scenarios; LLM-test-quality relevance (fault-enforcing tests are a growing problem). Risks: test-intent extraction is imperfect (tests are often poorly named); semantic-validity checking requires knowing correct behavior (circular for fault-enforcing tests); could create false confidence ("no zombies found" ≠ "all tests are good"); requires test-analysis infrastructure that may not exist.

**Stages.** (a) test-intent extraction prototype; (b) test-behavior mapping; (c) semantic-validity checking; (d) rotten-green detection; (e) `strata test-audit` report.

**Experiment.** Take the TEBench dataset or DrTest's rotten-test corpus; test whether Strata's semantic analysis detects them. If detection rate is comparable to specialized tools but with broader coverage (all three rot types), the zombie detector is viable.

**Speculation:** the problem is documented; the mechanism (test intent vs. code behavior) is plausible; the fault-enforcing detection is the hardest (requires knowing what's buggy).

### S3 — The Hidden Coupling Detector (the invisible protocols)

**Concept.** The most concrete overlooked need: **dependencies that exist in behavior but not in code structure.** "You are not paying for integration; you are paying compounding interest on a protocol that never admitted it was a protocol." Hidden coupling lives in shared tables used as APIs, status codes polled by unknown consumers, JSON columns written by "temporary" code, cron jobs "everyone knows about," and behavioral assumptions that were never documented. It causes incidents that "look random" — because the coupling was invisible.

Strata's answer: **behavioral coupling analysis**. Beyond static dependencies (imports, calls, shared types), Strata detects *behavioral* couplings: shared-state access patterns (multiple services reading/writing the same table/field), implicit ordering assumptions (service A must complete before service B starts), undocumented field semantics (column X means different things to different consumers), cross-service behavioral dependencies (service A's output format is service B's input format, but no contract declares it). The output: "the `subscriptions.status` field is read by 4 services, written by 2, and its values are interpreted differently by each — this is an implicit protocol with no contract, no versioning, and no owner."

**Connection.** Run-5's holobiont (the project isn't just the repo) + run-7's P6 unknown unknowns (invisible dependencies) + hidden-coupling research (documented production crisis) + the fact store's cross-service potential. The hidden coupling detector is the *behavioral* counterpart to static dependency analysis — seeing the threads that don't show in architecture diagrams.

**What would need to be true.** Cross-service fact aggregation (entities across service boundaries — needs LT5 boundary model or multi-repo analysis); shared-state access tracking (who reads/writes what data); behavioral-pattern detection (implicit ordering, format assumptions, semantic divergence); coupling classification (declared vs. implicit vs. tribal).

**Benefits/risks.** Benefits: addresses a documented production crisis; "invisible threads" report could prevent entire classes of "random" incidents; the "protocol that never admitted it was a protocol" framing is exactly right; could surface tribal knowledge before the person who holds it leaves. Risks: cross-service analysis requires data Strata may not have (multi-repo, runtime); behavioral-coupling detection is heuristic (implicit ≠ always bad); could create false positives (not all shared state is problematic); privacy/organizational politics (surfacing "tribal knowledge" could expose undocumented dependencies that teams prefer hidden).

**Stages.** (a) cross-service fact aggregation prototype; (b) shared-state access tracking; (c) behavioral-pattern detection; (d) coupling classification; (e) `strata coupling` report.

**Experiment.** Take a multi-service system with a known hidden-coupling incident (e.g., the `past_due`→`past-due` rename); check whether Strata's behavioral analysis would have flagged the shared `status` field as an implicit protocol. If yes, the detector has predictive value.

**Speculation:** the problem is documented; the mechanism (behavioral coupling beyond static deps) is plausible; the cross-service data requirements are the bottleneck.

### S4 — The Workaround Archaeologist (defensive code that forgot why)

**Concept.** A quieter overlooked need: **code that exists to work around bugs elsewhere, that outlived its reason, and that nobody remembers why.** The "defensive" null check that's been there for 5 years because of a bug that was fixed in version 2; the "temporary" retry logic that's now permanent; the "just in case" validation that masks a deeper problem. Workarounds accumulate like sediment — each one reasonable when added, collectively becoming unmaintainable complexity that nobody can remove because nobody knows why it's there.

Strata's answer: **workaround provenance tracing**. For suspicious-looking code (unusual null checks, defensive validations, retry loops, special cases), Strata traces its origin: when was it added, in what context, what bug/issue prompted it, does that bug still exist? The output: "this null check was added in commit X to work around bug Y in dependency Z; bug Y was fixed in version W (released 18 months ago); this workaround is probably obsolete — but 47 callers depend on its behavior, so removal requires care." The "workaround archaeology" report — the stratigraphy of defensive programming.

**Connection.** Run-1's paleontology (sediment, strata, deep time) + run-4's translation (workarounds as untranslatable artifacts — they encode context that doesn't survive translation) + git history + dependency version tracking + the fact store's provenance. The workaround archaeologist is the *temporal* counterpart to static analysis — seeing not just what the code does, but *why* it does it and whether the reason still holds.

**What would need to be true.** Suspicious-pattern detection (what looks like a workaround — heuristic); git-history correlation (when was this added, in what commit context); bug/issue tracking (was there a related bug report?); dependency-version tracking (was the triggering bug fixed?); obsolescence scoring (how likely is this workaround still needed?).

**Benefits/risks.** Benefits: addresses the quiet accumulation of defensive complexity; "workaround archaeology" is a concrete, actionable artifact; could unlock significant simplification (removing obsolete workarounds); connects to technical-debt reduction (workarounds are debt with a specific shape). Risks: suspicious-pattern detection is heuristic (not all unusual code is a workaround); bug/issue correlation requires data that may not exist; "probably obsolete" is probabilistic — removing a still-needed workaround is dangerous; could create false confidence ("this is probably safe to remove" needs human verification).

**Stages.** (a) suspicious-pattern detection prototype; (b) git-history correlation; (c) bug/issue tracking integration; (d) obsolescence scoring; (e) `strata workarounds` report.

**Experiment.** Take a codebase with known workaround accumulation (e.g., a legacy project with years of defensive patches); manually identify 10 workarounds; check whether Strata's provenance tracing correctly identifies their origins and obsolescence. If the tracing is accurate, the archaeologist is viable.

**Speculation:** the problem is real but under-articulated; the mechanism (provenance + obsolescence scoring) is plausible; the "probably obsolete" confidence is the hard part.

### S5 — The Implicit Business Rules Extractor (the organization's actual policy, recovered)

**Concept.** The most business-relevant overlooked need: **critical business logic is encoded in code but documented nowhere.** "The real business rules are in the code, not the wiki." Thresholds ("orders over $100 get free shipping"), special cases ("enterprise customers get priority support"), conditional logic ("if user is in EU, apply GDPR rules") — these encode organizational policy, but they're scattered across code, implicit in conditionals, and unknown to the business stakeholders who supposedly own them. When the person who wrote the code leaves, the policy leaves with them.

Strata's answer: **implicit business rule extraction**. From code patterns — threshold comparisons, conditional branches, special-case handling, configuration-driven behavior — Strata extracts candidate business rules: "this codepath implements 'orders over $100 get free shipping' (threshold: $100, condition: order total, effect: shipping = 0); this is not documented in any spec; here's the evidence, here's who should know about it." The output isn't "here's what the code does" — it's "here's what the *organization* has decided, encoded in code, whether or not anyone remembers deciding it." The "business logic archaeologist" — recovering the organization's actual policy from its implementation.

**Connection.** Run-2's intent layer (what the code was *meant* to do) + run-4's translation (business rules as the untranslatable residue — they don't survive language changes) + the fact store's pattern-recognition potential + business-stakeholder needs (they can't read code but need to know the rules). The implicit rules extractor is the *organizational* counterpart to code comprehension — seeing not just what the code does, but what the *business* decided.

**What would need to be true.** Business-rule pattern recognition (thresholds, conditionals, special cases — partially derivable from code structure); rule-confidence scoring (how likely is this a business rule vs. implementation detail); stakeholder-mapping (who should know about this rule?); documentation-gap detection (is this rule documented anywhere?); the humility to label extracted rules as *candidate* policy, not confirmed fact.

**Benefits/risks.** Benefits: addresses the "business logic is tribal knowledge" problem; could recover organizational policy after key-person departure; bridges the business-technical gap (stakeholders can't read code but can read rule descriptions); research contribution (nobody does semantic-level business-rule extraction). Risks: business-rule extraction is interpretive (not all conditionals are business rules); false positives could create "policy" that was never intended; stakeholder-mapping is speculative; could create political problems ("the code says we give free shipping over $100 but marketing says we don't" — who's right?).

**Stages.** (a) business-rule pattern recognition prototype; (b) rule-confidence scoring; (c) stakeholder-mapping heuristic; (d) documentation-gap detection; (e) `strata business-rules` report.

**Experiment.** Take a codebase with known business rules (e.g., an e-commerce system); manually document 10 rules; check whether Strata's extraction identifies them. If the extraction is accurate, the archaeologist is viable; if it produces too many false positives, the pattern-recognition needs refinement.

**Speculation:** the need is real and under-articulated; the mechanism (pattern recognition → rule extraction) is plausible; the interpretive nature is the hard part.

### S6 — The Ready-to-Resume Engine (attention residue, solved semantically)

**Concept.** The most human overlooked need: **developers lose their place every time they're interrupted, and the cost is real but unmeasured.** Attention residue is documented cognitive science — switching tasks ~13×/hour, ~6 min/task, residue persists after switching, "ready-to-resume" plans mitigate it. The problem isn't interruptions (they're inevitable) — it's that *resuming* is expensive because the context is gone. You come back to your code and spend 10 minutes reconstructing where you were, what you were doing, and what you were thinking.

Strata's answer: **semantic ready-to-resume context**. When a developer is interrupted (detected via IDE activity, calendar, or explicit signal), Strata captures their semantic position: what entities were they working on, what was the last change they made, what was the state of their mental model (what they were trying to do), what had changed in the codebase since they last looked. When they return, Strata provides: "you were working on `processOrder`; you added the null check 12 minutes ago; 3 files changed since you left (none affecting your work); you were trying to handle the edge case where order.total is null — here's the relevant code, here's what you were thinking (from your commit message), here's what changed." The "ready-to-resume" plan that attention-residue research says works — but generated semantically, not manually.

**Connection.** Run-2's memory/intent (what the developer was trying to do) + attention-residue research (ready-to-resume plans work) + the fact store's temporal tracking (LT6) + IDE/activity integration. The ready-to-resume engine is the *cognitive* counterpart to Strata's *semantic* facts — preserving not just what the code is, but where the *developer* was in their understanding of it.

**What would need to be true.** Interruption detection (IDE activity, calendar, explicit signal — partially feasible); semantic-position tracking (what entities, what changes, what state — needs LT6); mental-model capture (what were they trying to do — from commit messages, query history, edit patterns); resume-context generation (the "here's where you were" report); privacy framework (this is personal cognitive data).

**Benefits/risks.** Benefits: addresses a documented, universal cognitive cost; "ready-to-resume" is proven to work (attention-residue research); could significantly reduce context-switching cost; the semantic bookmark is a uniquely Strata artifact. Risks: interruption detection is invasive (monitoring developer activity); mental-model capture is speculative (we can't know what they were thinking); privacy concerns (cognitive tracking); could create surveillance culture ("the tool knows when you're not working"); the "flow protector" framing could be perceived as micromanagement.

**Stages.** (a) interruption-detection prototype; (b) semantic-position tracking; (c) mental-model capture heuristic; (d) resume-context generation; (e) `strata resume` report (opt-in, private).

**Experiment.** Take developers who context-switch frequently; provide manual "ready-to-resume" notes vs. Strata-generated resume context; measure time-to-resume and self-reported cognitive load. If Strata's context reduces resume time, the engine is viable; if the mental-model capture is too speculative, the direction needs a simpler version (just "here's what changed since you left").

**Speculation:** the need is documented; the mechanism (semantic position + resume context) is plausible; the privacy/mental-model challenges are significant.

## 6. Idea evolution

- **Run 1–7 seeds revisited:**
  - *Epistemic calibration (run 2)* → **Illusion of Understanding (S1)**: calibration asked "are stated confidences earned"; the illusion detector asks "are mental models accurate." Same honesty principle, applied to the developer's own cognition.
  - *Unknown unknowns (run 7 P6)* → **Illusion of Understanding (S1) + Hidden Coupling (S3)**: unknown unknowns surfaced invisible *facts*; the illusion detector surfaces invisible *beliefs*; hidden coupling surfaces invisible *relationships*. Three different lenses on the same gap.
  - *Coverage-that-lies (run 7 P2)* → **Zombie Test Detector (S2)**: coverage measures execution; zombie tests measure *semantic validity*. The coverage lie made concrete at the test level.
  - *Digital paleontology (run 1)* → **Workaround Archaeologist (S4)**: paleontology preserved artifacts; the archaeologist interprets them — not just "this code exists" but "this code exists *because* of X, and X is gone."
  - *Intent layer (run 2)* → **Implicit Business Rules (S5)**: intent captured what developers *meant*; business rules capture what the *organization decided* — the policy encoded in code, whether or not anyone remembers deciding it.
  - *Memory/self-model (run 2)* → **Ready-to-Resume (S6)**: the self-model tracked the system's state; ready-to-resume tracks the *developer's* state — the cognitive counterpart.
  - *Hidden coupling research* → **Hidden Coupling Detector (S3)**: the research documented the problem; Strata's behavioral analysis could detect it — the "invisible threads" report.
  - *Test-rot research* → **Zombie Test Detector (S2)**: the research identified three forms; Strata's semantic analysis could detect all three — the "zombie test" report.
  - *Attention-residue research* → **Ready-to-Resume (S6)**: the research proved ready-to-resume plans work; Strata could generate them semantically — the interruption-proof developer.
- **New combinations:**
  - Mental-model research × behavioral traces × semantic facts → S1.
  - Test-rot taxonomy × semantic diff × coverage analysis → S2.
  - Hidden-coupling research × cross-service facts × behavioral patterns → S3.
  - Paleontology × git history × dependency tracking → S4.
  - Intent layer × business-stakeholder needs × pattern recognition → S5.
  - Attention-residue research × semantic position tracking × LT6 → S6.
- **Set aside (seeds preserved):**
  - *Comment-code divergence detector* — "the comment says X, the code does Y"; concrete and useful; folded into S2's test-validity analysis (comments are a form of documentation that can lie).
  - *Config-criticality mapper* — "this env var affects 47 code paths"; interesting but narrow; noted.
  - *Scalability cliff detector* — "this is O(n²) at 10K users"; connects run-5 SOC; noted.
  - *Security-assumption verifier* — "this assumes auth but 3 callers don't check"; connects run-7 P2; noted.
  - *Edge-case surface mapper* — "3 documented edge cases but 14 actual ones"; connects S2; noted.
  - *Deprecated-but-critical finder* — "this deprecated function has 200 callers"; useful but narrow; noted.
  - *Happy-path bias detector* — "90% of tests cover happy path, 3 tests for 47 error conditions"; connects S2; noted.
  - *Implicit protocol detector* — S3's core mechanism; folded.
  - *Temporal coupling detector* — "these must complete within 50ms"; S3's behavioral coupling; folded.
  - *Resource assumption checker* — "this caches everything in memory"; S3's resource coupling; folded.
  - *Error-handling anti-pattern detector* — "this catch swallows all exceptions"; concrete but narrow; noted.
  - *Observability gap finder* — "this can fail 5 ways but logs 1"; connects run-5; noted.
  - *Type-semantics divergence detector* — "type says always User but 3 paths return null"; connects S1; noted.
  - *Concurrency hazard detector* — "shared state without synchronization"; concrete but narrow; noted.
  - *Migration completeness checker* — "12% of records still old format"; useful but narrow; noted.
  - *Feature-flag permanence tracker* — "this 'temporary' flag is 3 years old"; connects S4; noted.
  - *Cognitive load meter* — measuring developer cognitive load; invasive; noted.
  - *Flow-state protector* — protecting deep-work blocks; connects S6; folded.
  - *Meeting-to-code drift tracker* — "we decided X but code does Y"; connects run-3 spec drift; noted.
  - *Decision-to-implementation decay* — decisions that decay if not implemented; connects run-2 intent; noted.
  - *Personal knowledge decay tracker* — "you haven't touched this in 6 months; here's what you knew"; connects S6; noted.
  - *Expertise illusion detector* — S1's senior-dev variant; folded.
  - *Coordination tax reducer* — "three people touching the same region"; connects S3; noted.
  - *Semantic work-in-progress awareness* — "who's working on what conceptually"; connects S3; noted.
  - *Bus-factor you don't know you have* — knowledge concentration risk; connects run-2 succession; noted.
  - *Dependency you don't know you have* — S3's core; folded.
  - *The forgotten-you problem* — developers forgetting their own code; S6's personal memory; folded.
  - *The 3am-you problem* — the on-call self who needs context at 3am; S6's resume context; folded.
  - *Reviewer-state model* — "this reviewer has reviewed 23 PRs; attention degraded"; connects run-7 P4; noted.
  - *Sprint-ghost problem* — work that was planned but never happened; connects run-7 P1; noted.
  - *Documentation-that-lies detector* — doc-vs-reality diff; run-7 variant; noted.
  - *Assumption-that-lied detector* — S1's assumption variant; folded.
  - *Invariant-that-drifted detector* — S2's invariant variant; folded.
  - *Contract-that-changed-silently detector* — S3's contract variant; folded.
  - *Behavior-that-shifted detector* — S5's behavior variant; folded.
  - *Meaning-that-decayed detector* — S4's meaning variant; folded.
  - *Question-you-didn't-know-to-ask detector* — S1's question variant; folded.
  - *Answer-you-needed-but-didn't-get detector* — S6's answer variant; folded.
  - *Tool-that-misled-you detector* — S1's tool variant; folded.
  - *Metric-that-lied detector* — coverage-that-lies; run-7; folded.
  - *Dashboard-that-hid-the-fire detector* — S3's dashboard variant; folded.

## 7. Research and evidence

### What the research established

- **The illusion of understanding is documented and measurable.** SLR on mental models (2023): mental models guide work and influence performance; "atoms of confusion" research (FSE 2017, 2020): developers systematically misunderstand small code patterns; "correct hand-evaluations do not imply understanding"; comparative comprehension: developers "overestimate whether behavior is equivalent." *Supports S1 — the mental-model-vs-reality gap is real, documented, and invisible.*
- **Test rot has three documented forms, all undetected by coverage.** Rotten green tests (DrTest: 294 in Pharo; Google Test: 183 in LLVM); test-stale (TEBench: hardest type, F1 ~36%); fault-enforcing tests (LLM-generated: 8-17%, persist 83-91%). *Supports S2 — the zombie test problem is multi-faceted and coverage metrics can't catch it.*
- **Hidden coupling is documented as a production crisis.** "Compounding interest on a protocol that never admitted it was a protocol"; implicit contracts cause "random" incidents; "the system works — until the person who remembers the dependency is unavailable"; "if the contract only lives in working code and tribal memory, it is not stable enough." *Supports S3 — the invisible-protocol problem is real and documented.*
- **Attention residue is documented cognitive science.** Developers switch ~13×/hour, ~6 min/task; residue persists after switching; "ready-to-resume" plans mitigate it; "proportional to how much context is switched." *Supports S6 — the cognitive cost is real, measured, and mitigable.*

### What it did not establish

- Whether Strata can infer developer mental models from behavioral traces with sufficient accuracy (S1 — the hardest inference problem).
- Whether semantic test-validity checking can detect all three rot forms without excessive false positives (S2 — test-intent extraction is imperfect).
- Whether behavioral-coupling detection works from static facts alone, or requires runtime data (S3 — implicit coupling may only be visible dynamically).
- Whether workaround provenance can be traced accurately enough to assess obsolescence (S4 — requires bug/issue correlation data).
- Whether business-rule extraction produces interpretable results or just noise (S5 — pattern recognition is inherently interpretive).
- Whether interruption detection + mental-model capture is feasible without invasive surveillance (S6 — the privacy challenge is fundamental).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations; mental-model research; test-rot taxonomy and detection results; hidden-coupling documentation; attention-residue cognitive science.
- **Inference:** that behavioral traces can reveal mental models; that semantic analysis detects test rot; that behavioral coupling is detectable from facts; that workaround provenance is traceable; that business rules are extractable; that ready-to-resume context reduces cognitive load.
- **Speculation:** every developed direction beyond prototype; all claims about real-world effectiveness; the "illusion detector" as a product category; the privacy implications of cognitive tracking.

## 8. Risks, tradeoffs, and open questions

### Technical

- **Mental-model inference is the hardest problem.** S1 requires inferring what a developer *thinks* from behavioral traces — fundamentally speculative; false positives could be confrontational ("the tool says you're wrong").
- **Test-intent extraction is imperfect.** S2 requires knowing what a test *claims* to verify — tests are often poorly named, over-broad, or misleading; the extraction may be as unreliable as the tests themselves.
- **Behavioral coupling may require runtime data.** S3's implicit couplings might only be visible dynamically (timing, data flow at runtime); static analysis may miss the "protocol that never admitted it was a protocol."
- **Workaround obsolescence is probabilistic.** S4's "probably obsolete" requires knowing whether the triggering bug still exists — which requires bug-tracking data that may not be integrated.
- **Business-rule extraction is interpretive.** S5's pattern recognition will produce false positives (not all conditionals are business rules); the interpretive nature is inherent.
- **Interruption detection is invasive.** S6's cognitive tracking raises fundamental privacy questions; "the tool knows when you're not working" is a surveillance concern.

### Social / ethical / legal

- **The illusion detector could be perceived as surveillance.** S1's mental-model inference analyzes developer behavior — even opt-in, it could feel like "the tool is watching me think."
- **Zombie test detection could create false confidence.** S2's "no zombies found" could be read as "all tests are good" — the detection is incomplete by nature.
- **Hidden coupling surfacing could expose political problems.** S3's "tribal knowledge" detection could reveal undocumented dependencies that teams prefer hidden — organizational friction.
- **Workaround removal could be dangerous.** S4's "probably obsolete" could lead to removing still-needed workarounds; the confidence level must be explicit.
- **Business-rule extraction could create political problems.** S5's "the code says X but marketing says Y" could expose organizational contradictions — who's right?
- **Ready-to-resume could enable micromanagement.** S6's cognitive tracking could be used to monitor productivity — "the tool knows you were distracted" becomes a surveillance tool.

### Environmental

- **Analysis compute cost.** All six directions add compute; S1's mental-model inference and S6's interruption tracking are particularly expensive; the "green" note applies.

### Open questions run 8 adds

1. **Can Strata model what developers *think*, or only what *is*?** S1 is the deepest direction but also the most speculative — the mental-model inference problem may be unsolvable with current evidence sources. The question: is the "what they think" side of model-reality divergence accessible, or does it require a fundamentally different kind of tool (e.g., explicit elicitation)?
2. **Are latent needs discoverable, or only confirmable?** Run 8's premise is that developers don't know they need these things — but how do you validate a need the user can't articulate? The experiments must rely on *outcome* measures (fewer bugs, faster resume) rather than *stated* needs.
3. **Where does the cognitive tracking boundary lie?** S1 and S6 both require observing developer behavior/cognition — the privacy line between "helpful context" and "surveillance" is unclear and culturally dependent.
4. **Does surfacing hidden coupling help or hurt?** S3's "invisible threads" report could prevent incidents — or could expose dependencies that teams prefer to keep informal (for political or practical reasons). The organizational dynamics matter as much as the technical detection.

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| R1 | Behavioral-trace → mental-model inference on one developer's history; manual validation | S1 | High | Whether mental models are inferable at all |
| R2 | Test-intent extraction on TEBench/DrTest corpus; measure detection rate | S2 | Medium | Whether zombie-test detection is viable |
| R3 | Behavioral-coupling analysis on multi-service system with known hidden-coupling incident | S3 | High | Whether implicit couplings are statically detectable |
| R4 | Workaround provenance tracing on legacy codebase with known workaround accumulation | S4 | Medium | Whether workaround archaeology is feasible |
| R5 | Business-rule extraction on e-commerce codebase with known rules | S5 | Medium | Whether implicit rules are extractable |
| R6 | Ready-to-resume prototype: semantic position + context on interruption | S6 | Medium | Whether resume context reduces cognitive load |
| R7 | Explicit "what do you think this does?" prompt vs. behavioral-trace inference | S1 | Low | Whether elicitation beats inference for mental models |
| R8 | Comment-code divergence detection on fixture with known stale comments | S2 variant | Low | Whether documentation drift is detectable |

**Dependencies:** behavioral-trace collection (S1, S6); test-analysis infrastructure (S2); cross-service fact aggregation (S3); git-history + bug-tracking integration (S4); pattern-recognition for business rules (S5); interruption detection (S6); LT6 temporal identity (S4, S6); privacy framework (S1, S6).

## 10. Idea ledger (run 8)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Illusion of Understanding Detector | Mental-model-vs-reality divergence reports | Mental-model research + behavioral traces | **Developed (S1)** |
| 2 | Model-Reality Diff | "You believe X; reality is Y" | S1 + semantic facts | Combined → S1 |
| 3 | Behavioral-Trace Mental-Model Inference | Queries/edits/comments → inferred beliefs | S1 + HCI | Evolving — S1 mechanism |
| 4 | Zombie Test Detector | Tests that pass but test nothing/wrong/outdated | Test-rot research + semantic diff | **Developed (S2)** |
| 5 | Rotten-Green-Test Finder | Assertions never execute | S2 + DrTest/Google Test | Combined → S2 |
| 6 | Test-Stale Identifier | Pass but validate outdated behavior | S2 + TEBench | Combined → S2 |
| 7 | Fault-Enforcing Test Detector | LLM tests that preserve bugs | S2 + LLM-test research | Evolving — S2 hardest form |
| 8 | Hidden Coupling Detector | Behavioral couplings beyond static dependencies | Hidden-coupling research + cross-service facts | **Developed (S3)** |
| 9 | Implicit Protocol Extractor | "The protocol that never admitted it was a protocol" | S3 + integration contracts | Combined → S3 |
| 10 | Tribal-Knowledge Dependency Mapper | Dependencies living only in people's heads | S3 + hidden coupling | Combined → S3 |
| 11 | Behavioral Coupling Analysis | Shared-state, ordering, format assumptions | S3 + runtime behavior | Combined → S3 |
| 12 | Workaround Archaeologist | Defensive code that outlived its reason | Paleontology + git history | **Developed (S4)** |
| 13 | Defensive-Code Provenance | When/why was this workaround added? | S4 + provenance | Combined → S4 |
| 14 | Obsolete-Workaround Detector | "Bug X was fixed; this can probably be removed" | S4 + dependency tracking | Combined → S4 |
| 15 | Implicit Business Rules Extractor | Business logic encoded but undocumented | Intent layer + business needs | **Developed (S5)** |
| 16 | Business-Logic Archaeologist | Recovering organizational policy from code | S5 + archaeology | Combined → S5 |
| 17 | Undocumented Policy Recovery | "The real rules are in the code, not the wiki" | S5 + knowledge management | Combined → S5 |
| 18 | Ready-to-Resume Engine | Semantic context preservation across interruptions | Attention-residue research + memory | **Developed (S6)** |
| 19 | Semantic Bookmark | "You were here; here's what changed" | S6 + LT6 | Combined → S6 |
| 20 | Interruption-Proof Developer | Cheap context recovery after interruptions | S6 + flow research | Combined → S6 |
| 21 | Comment-Code Divergence Detector | "Comment says X; code does Y" | S2 + documentation | Evolving — S2 variant |
| 22 | Config-Criticality Mapper | "This env var affects 47 code paths" | Configuration analysis | Set aside — narrow |
| 23 | Scalability Cliff Detector | "O(n²) at 10K users" | Performance + run-5 | Set aside — noted |
| 24 | Security-Assumption Verifier | "Assumes auth; 3 callers don't check" | Security + run-7 | Set aside — noted |
| 25 | Edge-Case Surface Mapper | "3 documented, 14 actual" | S2 + boundary analysis | Evolving — S2 variant |
| 26 | Deprecated-but-Critical Finder | "200 callers of deprecated function" | API lifecycle | Set aside — narrow |
| 27 | Happy-Path Bias Detector | "90% happy path, 3 tests for 47 errors" | S2 + test coverage | Evolving — S2 variant |
| 28 | Temporal Coupling Detector | "Must complete within 50ms" | S3 + timing | Combined → S3 |
| 29 | Resource Assumption Checker | "Caches everything in memory" | S3 + resource analysis | Combined → S3 |
| 30 | Error-Handling Anti-Pattern Detector | "Catch swallows all exceptions" | Code quality | Set aside — narrow |
| 31 | Observability Gap Finder | "Can fail 5 ways, logs 1" | Run-5 + observability | Set aside — noted |
| 32 | Type-Semantics Divergence Detector | "Type says User; 3 paths return null" | S1 + type systems | Evolving — S1 variant |
| 33 | Concurrency Hazard Detector | "Shared state without sync" | Concurrency analysis | Set aside — narrow |
| 34 | Migration Completeness Checker | "12% still old format" | S4 + migration | Set aside — narrow |
| 35 | Feature-Flag Permanence Tracker | "'Temporary' flag is 3 years old" | S4 + flags | Evolving — S4 variant |
| 36 | Cognitive Load Meter | Measuring developer cognitive load | HCI + S6 | Set aside — invasive |
| 37 | Flow-State Protector | Protecting deep-work blocks | S6 + flow research | Combined → S6 |
| 38 | Meeting-to-Code Drift Tracker | "We decided X; code does Y" | Spec drift + meetings | Set aside — noted |
| 39 | Decision-to-Implementation Decay | Decisions that decay if not implemented | Intent layer + time | Evolving — run-2 connection |
| 40 | Personal Knowledge Decay Tracker | "Haven't touched this in 6 months" | S6 + memory | Evolving — S6 variant |
| 41 | Expertise Illusion Detector | Senior-dev variant of S1 | S1 + expertise | Combined → S1 |
| 42 | Coordination Tax Reducer | "Three people on same region" | S3 + teams | Evolving — S3 variant |
| 43 | Semantic Work-in-Progress Awareness | "Who's working on what conceptually" | S3 + collaboration | Evolving — S3 variant |
| 44 | Bus-Factor You Don't Know You Have | Knowledge concentration risk | Succession + S3 | Set aside — touched |
| 45 | The Forgotten-You Problem | Developers forgetting their own code | S6 + memory | Combined → S6 |
| 46 | The 3am-You Problem | On-call self needing context at 3am | S6 + on-call | Combined → S6 |
| 47 | Reviewer-State Model | "23 PRs today; attention degraded" | Run-7 P4 + reviewer state | Evolving — noted |
| 48 | Sprint-Ghost Problem | Planned work that never happened | Run-7 P1 + planning | Set aside — noted |
| 49 | Documentation-that-Lies Detector | Doc-vs-reality diff | Run-7 variant | Evolving — noted |
| 50 | Assumption-that-Lied Detector | S1's assumption variant | S1 + assumptions | Combined → S1 |
| 51 | Invariant-that-Drifted Detector | S2's invariant variant | S2 + invariants | Combined → S2 |
| 52 | Contract-that-Changed-Silently Detector | S3's contract variant | S3 + contracts | Combined → S3 |
| 53 | Behavior-that-Shifted Detector | S5's behavior variant | S5 + behavior | Combined → S5 |
| 54 | Meaning-that-Decayed Detector | S4's meaning variant | S4 + meaning | Combined → S4 |
| 55 | Question-you-Didn't-Know-to-Ask Detector | S1's question variant | S1 + questions | Combined → S1 |
| 56 | Answer-you-Needed-but-Didn't-Get Detector | S6's answer variant | S6 + answers | Combined → S6 |
| 57 | Tool-that-Misled-You Detector | S1's tool variant | S1 + tools | Combined → S1 |
| 58 | Metric-that-Lied Detector | Coverage-that-lies | Run-7 | Combined → S2 |
| 59 | Dashboard-that-Hid-the-Fire Detector | S3's dashboard variant | S3 + dashboards | Combined → S3 |

## 11. Closing synthesis

### What run 8 adds to the eight-run arc

Runs 1–7 scaled outward then inward: epistemic → organism → forge → translator → earth-systems → civilization → stated developer pain. Run 8 asks the hardest question yet: **what do developers need without knowing it?** The discovery: the latent needs are documented in adjacent fields — mental-model research, test-rot studies, hidden-coupling postmortems, attention-residue cognitive science — and they share a common shape: **the gap between what a developer believes and what is true**.

The six directions:

- **S1 (Illusion of Understanding)** is the deepest — the mental-model-vs-reality gap is documented, measurable, and invisible; "you can't fix a mental model you don't know is wrong." The hardest inference problem but the most profound need.
- **S2 (Zombie Tests)** is the most concrete — three documented rot forms, all undetected by coverage; "tests that pass but test nothing" is a universal problem.
- **S3 (Hidden Coupling)** is the most production-relevant — "the protocol that never admitted it was a protocol" causes "random" incidents; behavioral coupling detection could prevent them.
- **S4 (Workaround Archaeologist)** is the most archaeological — defensive code that outlived its reason; the stratigraphy of "just in case" code.
- **S5 (Implicit Business Rules)** is the most organizational — "the real business rules are in the code, not the wiki"; recovering policy from implementation.
- **S6 (Ready-to-Resume)** is the most human — attention residue is documented cognitive science; semantic context preservation could make interruptions cheap.

### The eight-run meta-arc

Across eight runs, Strata's far-future resolved into a complete shape — and run 8 revealed that the deepest needs are the ones developers can't articulate:

1. **Understand** (run 1): evidence, provenance, unknowns, calibration.
2. **Remember** (run 2): memory, intent, self-model, ecology.
3. **Act** (run 3): proof-carrying change, folds, spec-drift.
4. **Become** (run 4): translate, gloss, revive.
5. **Read the Earth** (run 5): sediment, fire, behavior, body, criticality.
6. **Read the Civilization** (run 6): machine minds, deep time, regulated infrastructure, dark matter.
7. **Serve the Developer** (run 7): estimation, merge safety, review triage, breakage surfaces — stated pain.
8. **Serve the Unconscious Developer** (run 8): illusion of understanding, zombie tests, hidden coupling, workarounds, business rules, attention debt — latent pain.

The arc suggests Strata's deepest potential is not just understanding *code* but understanding *the gap between belief and reality* — in the code (run 7), in the developer's mental model (run 8), in the organization's undocumented policy (run 8), in the system's hidden couplings (run 8). The "far future" keeps resolving into the near present: the needs were always there, waiting for a tool that could see them.

### What to keep in view

1. **S1 (Illusion of Understanding) is the philosophical core.** It asks the question no tool has asked: "what do you *think* this code does, and is it wrong?" The inference problem is hard, but even partial success (flagging high-confidence divergences) could prevent catastrophic misunderstandings. The elicitation alternative (explicit "what do you think?" prompts) is worth exploring.
2. **S2 (Zombie Tests) is the most actionable.** Test rot is documented, multi-faceted, and universally relevant; semantic test-validity checking is a natural extension of Strata's existing diff/coverage machinery; the TEBench/DrTest datasets provide evaluation ground truth.
3. **S3 (Hidden Coupling) is the most production-relevant.** "Random" incidents caused by invisible protocols are a documented crisis; behavioral coupling detection could prevent them; the cross-service data requirements are the bottleneck but LT5's boundary model points the way.
4. **S4 (Workaround Archaeologist) is the most poetic.** "This code exists because of a bug that was fixed 18 months ago" is a sentence every developer wants to hear; the stratigraphy of defensive programming is a uniquely Strata artifact.
5. **S5 (Implicit Business Rules) is the most organizational.** "The real business rules are in the code, not the wiki" is a truth every enterprise knows and nobody acts on; recovering policy from implementation could bridge the business-technical gap.
6. **S6 (Ready-to-Resume) is the most human.** Attention residue is documented cognitive science; semantic context preservation could make the universal cost of interruption cheap; the privacy challenge is real but the opt-in framing could work.
7. **The latent-needs validation problem is the meta-challenge.** How do you validate a need the user can't articulate? The answer: outcome measures, not stated needs. Fewer bugs (S1/S2), fewer incidents (S3), less resume time (S6), recovered policy (S5). The experiments must measure *results*, not *satisfaction*.

### Handoff notes

- **What was done:** eighth full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-8.md`. Read-only inspection plus git state check (HEAD unchanged). Only `docs/` written; no code executed.
- **What was inspected:** all run-1/2/3/4/5/6/7 materials; repo confirmed unchanged since run 2.
- **What remains:** all six developed directions are proposals. Cheapest probes: R2 (test-rot dataset), R8 (comment-code divergence), R7 (elicitation vs. inference) — all testable on fixtures without new infrastructure.
- **Where to look:** run-1 (epistemic), run-2 (organism), run-3 (forge), run-4 (translator), run-5 (earth-systems), run-6 (civilization), run-7 (stated pain), this report (latent pain); `decisions/` for LT6 status; the semantic-diff and coverage docs for S2 prerequisites.
- **Uncertainty:** whether mental models are inferable from behavioral traces; whether test-intent extraction is reliable; whether behavioral coupling is statically detectable; whether workaround obsolescence can be assessed; whether business-rule extraction produces signal vs. noise; whether cognitive tracking crosses privacy lines.

---

*Eighth exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness. This run's directions carry the highest *inference* risk of all eight — latent needs are harder to validate than stated ones, and several directions (S1, S6) require observing developer cognition, which raises fundamental privacy questions. The report has tried to distinguish which latent needs are *detectable* (S2, S3, S4) from which are *inferable* (S1, S5, S6).*

**Last updated:** 2026-12-09
