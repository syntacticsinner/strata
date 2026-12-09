# Project Dreaming, Run 4: The Tower and the Rosetta — Strata as Translator

**Date:** 2026-12-09
**Type:** Exploratory report (fourth run; not a roadmap, decision record, or commitment)
**Scope:** Fresh possibility-space exploration; this run takes up the cross-language conversion thread and pushes the scribe/hands arc to its limit
**Relationship to runs 1–3:** [Run 1](project-dreaming-far-future-2026-12-09.md) = epistemic infrastructure. [Run 2](project-dreaming-far-future-2026-12-09-run-2.md) = organism/ecology. [Run 3](project-dreaming-far-future-2026-12-09-run-3.md) = the forge (evidence-typed change). Run 4 asks the question those runs made inevitable: *if Strata can understand six languages and change code safely, what happens when the change is translation itself?*

## 1. Executive summary

**The project's apparent core.** Unchanged: Strata is a software-understanding platform — typed provenance-carrying facts over six language frontends, build-model parsers, variants, analyses, concepts, and a v1 plugin runtime. Repo state unchanged since run 2 (HEAD `98af828`).

**The most important possibilities discovered.** Run 4's central discovery is that Strata's architecture sits at an unusually privileged position for cross-language work — and that the project's own "no universal IR" decision, which looks like a constraint on translation, is actually its *licensing condition*:

- **Strata already has the interlingua problem solved for *understanding*.** Six frontends lower into one canonical `SemanticFile`; call graphs, concepts, variants, and diff already operate cross-language. What doesn't exist is the *translation* layer — and it doesn't need a universal IR to exist, because translation can be **pairwise, evidence-bounded, and loss-declared** rather than universal.
- **Chomsky saw this coming.** His warning that deep universals "do not imply that there is any point by point correspondence between particular languages" is the exact argument for pairwise mappings over universal IR — Strata's architecture is more translation-theory-native than its docs realize.
- **The field is converging on Strata's gap.** TransCoder proved unsupervised ML translation works partially (function-level, no guarantees); TeTRIS proved transpiler bugs are subtle and undertested; LLMLIFT proved LLM+verification lifting works for DSLs; Nida's formal/dynamic equivalence and Venuti's domestication/foreignization give the vocabulary for what "good translation" even means for code.
- **"Subtitles, not dubbing"** may be the killer near-term product: reading foreign-language code through familiar concepts, with every construct carrying interlinear-gloss provenance — thick translation for polyglot codebases.

**The central opportunity or question.** Runs 1–3 asked what Strata can tell, remember, and do. Run 4 asks what happens when *doing* means *translating*. The question: does Strata want to be the **honest translator** — the system that moves code between languages while declaring exactly what was lost, what was gained, and what could not be carried? The Tower of Babel warns that translation is hubris; the Rosetta Stone suggests it's also archaeology. Strata's answer could be: *translation as a provenance-preserving act, never a conquest*.

## 2. Project understanding

### What was inspected

- All materials from runs 1–3 plus this run's report.
- `git log`/`git status` — HEAD unchanged at `98af828`; only dreaming reports untracked.

### Project model (carried forward)

- **Observed:** Six frontends (Rust/Python/Go/C/JS/TS) lower into canonical `SemanticFile`; cross-language call graphs, concept classification, semantic diff, variants, fact store with provenance/certainty; plugin runtime v1; `strata-entities/1` export.
- **Documented:** "No universal IR" decision (`decisions/no-universal-ir.md`); cross-language boundary modeling proposed (LT5); LT1 compiler-backed producers; LT11 interchange adapters.
- **Inferred:** The canonical model already functions as a *pivot* for understanding — the missing piece for translation is pairwise *mappings*, not a new IR. The semantic fabric's explicit-mappings principle (architecture overview §4) is literally a translation-memory architecture.
- **Unknown:** Whether the project wants translation ambitions at all; the docs discuss cross-language *understanding* (boundaries, workflows) but never cross-language *conversion*.

### New assumption for this run

User explicitly suggested cross-language conversion as "one interesting aspect" and invited out-of-the-box continuation of the last arc. This run treats translation/transpilation as legitimate far-future direction, while flagging that the docs' silence on conversion is itself meaningful — Strata may have deliberately avoided the transpiler space (correctly: it's a different product category with different risks).

## 3. Inspiration research

Four searches in the translation/transpilation domain — all disjoint from runs 1–3.

### 3.1 Machine translation of code (TransCoder and successors)

- **Rozière & Lample, "Unsupervised Translation of Programming Languages"** (NeurIPS 2020; ai.meta.com blog; github.com/facebookresearch/TransCoder — now deprecated in favor of CodeGen) — first fully unsupervised neural transcompiler; C++↔Java↔Python at function level; ~90% Java→C++, ~75% C++→Java, ~69% Java→Python correctness; monolingual training, no parallel data needed; new eval metric (computational accuracy). *Supports:* ML translation is real but partial, function-level, correctness-unverified.
- **"Verified Code Transpilation with LLMs" (LLMLIFT)** (NeurIPS 2024) — LLM-based verified lifting for DSLs; uses LLMs to generate programs AND equivalence proofs; outperforms symbolic tools with less effort.
- **"Formal Verification of Code Conversion: A Comprehensive Survey"** (MDPI Technologies, 2024) — proof-based, symbolic execution, assertion approaches; notes non-deterministic LLM translators are hard to model formally.
- **TeTRIS** (ACSAC 2025, futures.cs.utah.edu PDF) — general-purpose fuzzer for transpiler bugs; "no effective techniques currently exist"; transpiler failures include "outright failures, or worse, subtle-yet-incorrect execution behavior."
- *Connection:* the field has (a) partial ML translation without guarantees, (b) verified lifting for narrow DSLs, (c) fuzzing for correctness — and a gaping middle: **evidence-bounded translation for general-purpose languages at scale**. That middle is Strata-shaped.

### 3.2 MLIR and the multi-level IR lesson

- **MLIR** (mlir.llvm.org/docs/Rationale; arXiv 2002.11054 "MLIR: A Compiler Infrastructure for the End of Moore's Law") — "a multi-level IR" representing domain-specific abstractions "all the way down to the machine level"; explicitly NOT a source language and NOT universal: "little builtin, everything customizable"; designed so investment in IR infrastructure yields returns across targets.
- *Connection:* MLIR succeeded *because* it avoided the universal-IR trap — it's a ladder of levels with explicit lowering, not a flattened common denominator. Strata's "semantic fabric" (multiple representations + explicit mappings) is the same philosophy at a different altitude. The no-universal-IR decision is validated by MLIR's success, not contradicted by it.

### 3.3 Translation theory (Nida, Venuti, Appiah, Chomsky)

- **Eugene Nida, "Toward a Science of Translating" (1964)** — formal correspondence (match source form) vs. dynamic/functional equivalence (match receptor response/effect); formal correspondence "distorts the grammatical and stylistic patterns of the receptor language"; back-transformation rules preserve message through form changes.
- **Noam Chomsky's warning** (quoted in Nida literature): deep formal universals "do not imply that there is any point by point correspondence between particular languages."
- *Connection:* Nida's formal↔dynamic axis maps to code translation's literal-vs-idiomatic axis; "equivalent effect" = behavioral equivalence; Chomsky's warning is the anti-universal-IR argument in linguistic form. Strata's evidence-bounded pairwise mappings are the engineering answer to Chomsky's caution.

## 4. Dreaming overview

### Lenses used (all disjoint from runs 1–3)

1. **Translation studies** — formal vs. dynamic equivalence, domestication vs. foreignization (Venuti), thick translation (Appiah), translation memory, pivot languages, false friends, calques, interference, translationese.
2. **Interpretation modes** — consecutive vs. simultaneous; subtitles vs. dubbing; post-editing (MTPE); localization vs. transcreation.
3. **Linguistic lifecycle** — endangered languages, heritage speakers, language nests, pidgin→creole stabilization, dead languages revived, death certificates.
4. **The Tower of Babel** — hubris, confusion of tongues, the warning against forced unification.
5. **The Rosetta Stone** — trilingual inscription as key to dead languages; the fact store as rosetta.
6. **Migration** — code immigrants, assimilation pressure, heritage language maintenance, accent/foreignness.
7. **Diplomacy** — interpreters, embassies, extraterritoriality, false friends between neighbors.
8. **Assumption reversals** — what if translation were the *primary* function and understanding the byproduct? What if Strata refused to translate universally but excelled at pairs? What if "untranslatable" were a celebrated category?
9. **Out-of-box continuation of run-3 arc** — the forge's hands now reach across languages; what does "safe change" mean when the change is *being someone else*?

### Range of possibilities

~35 ideas (ledger §10), including: *semantic subtitles*, *the transcreation engine*, *back-translation oracle*, *false friends registry*, *language nests*, *the loss ledger*, *the Babel fish*, *translationese detection*, *interference catalog*, *calque patterns*, *the untranslatable museum*, *embassy code*, *pidgin→creole lifecycle*, *dead language mid-translation*, *the interpreters' corps*, *exformation of translation*, and *the Rosetta fact store*.

### Constraint suspension

Same protocol. The translation ideas deliberately violate the "no universal IR" decision *in appearance only* — the whole point of run 4 is discovering that pairwise translation doesn't need it. Feasibility, market, and safety bracketed during generation.

## 5. Developed possibilities

Six directions. Mix: two grounded (subtitles, false friends), two ambitious (transcreation engine, language nests), one experimental (back-translation oracle), one framing/protocol (loss ledger/Babel).

### I1 — Semantic Subtitles / Interlinear Gloss (thick translation for code)

**Concept.** The most grounded and possibly most delightful direction: **don't translate the code — gloss it.** Reading a Rust codebase as a Python programmer (or vice versa) shouldn't require translation; it should offer *subtitles*: every construct annotated with its meaning in the reader's native conceptual vocabulary, plus its interlinear-gloss provenance — "this `match` arm with guard ↔ Python `elif` chain via mapping M-17; confidence: high; loss: Rust's exhaustiveness checking has no Python equivalent; the `?` operator's early-return semantics differ from Python's exception flow."

This is Appiah's "thick translation" for code: translation supplemented by annotation rather than replacement. Venuti's "foreignization" strategy — keep the source's foreignness visible rather than domesticating it — is exactly right for code: you *want* to see that Rust lifetimes have no Python analog, not have it smoothed away.

**Connection.** Six frontends already produce `SemanticFile`; the canonical model is the pivot; what's missing is the **cross-language mapping layer** — per-construct correspondences with confidence and loss annotations. Concept definitions already provide the "reader's vocabulary" (a Python dev's concept of "handler" maps to Rust's `impl` blocks differently than to Go's `http.Handler`). `strata concepts` + `strata entities` + a new `strata gloss` could deliver this.

**What would need to be true.** A cross-language mapping schema (construct ↔ construct, per language pair, with confidence/loss/conditions); concept definitions rich enough to serve as "reader vocabularies"; UI/query surface for gloss rendering (CLI first, LSP later).

**Benefits/risks.** Benefits: polyglot teams get real onboarding ("read the Go service through your Python lens"); agents get vocabulary-aligned context; education (learn Rust by reading it as Python); the "thick translation" framing keeps foreignness visible = honest. Risks: mapping completeness is unbounded; glosses could overwhelm (thick translation done badly is cluttered); per-pair mappings need maintenance as languages evolve.

**Stages.** (a) mapping schema + 20–30 mappings for one pair (Python↔Rust or JS↔TS — easiest); (b) `strata gloss` prototype on fixture; (c) concept-vocabulary alignment; (d) LSP/editor integration later.

**Experiment.** Give a Python-fluent reader a small Rust module with and without glosses; measure comprehension time and misreading rate. The hypothesis: glosses reduce misreading of foreign constructs more than they add reading time.

**Speculation:** grounded near-term; the "product" framing (thick translation for code) is novel.

### I2 — The Transcreation Engine (pairwise, loss-budgeted translation)

**Concept.** The ambitious core: Strata as a **translation planning engine**, not a transpiler. It doesn't emit target code directly — it emits *translation plans*: which source constructs map to which target constructs, what is preserved formally vs. dynamically (Nida's axis), what is lost, what is gained, what requires human/LLM judgment, and what verification evidence will be needed post-translation. Execution partners (human developers, LLMs, existing transpilers like TransCoder-style systems or OpenRewrite-style recipes) do the mechanical rewriting; Strata's semantic-diff-of-understanding verifies the result against the plan's declared expectations.

**The Babel resolution:** no universal IR required. Chomsky's warning is honored — Strata assumes NO point-by-point correspondence; mappings are empirical, per-pair, evidence-tagged, and explicitly incomplete. The canonical model is the *pivot for planning*, not a flattening. "Transcreation" (adaptation that preserves function, not form) is the correct goal — Nida's dynamic equivalence for code.

**Connection.** Run-3's forge (evidence-typed change) + run-3's origami (fold catalog) + LT5 boundary model + LT1 compiler-backed producers (for verification). The pipeline: source semantics → translation plan (loss budget, mappings, verification requirements) → execution → semantic-diff verification → provenance record of the whole act.

**What would need to be true.** Per-pair mapping coverage sufficient for plans (start narrow: Python→Rust or Java→Kotlin); loss-budget schema; verification machinery (semantic diff across languages — hard!); execution partners; legal clarity on generated-code provenance.

**Benefits/risks.** Benefits: language migration becomes evidence-auditable; COBOL→modern revival gets a principled path; AI-transpiled code gets verification Strata provides; the "honest translator" brand is unique. Risks: translation plans could give false confidence (plan ≠ proof); per-pair coverage is a long tail; LLM execution partners hallucinate — Strata's verification must catch semantic drift, which is itself hard; liability for mistranslation.

**Stages.** (a) translation-plan schema + loss-budget vocabulary; (b) `strata translate-plan` on fixture pair (proposal only); (c) semantic-drift verification prototype; (d) one narrow pair end-to-end pilot; (e) broader pairs.

**Experiment.** Take a 50-line Python function with known Rust equivalent; hand-write a translation plan with loss budget; check whether the plan's predicted losses match actual semantic differences found by diffing the two implementations' Strata fact profiles.

**Speculation:** ambitious; the planning/verification split is the honest version of what TransCoder/LLMLIFT attempt end-to-end.

### I3 — Back-Translation Oracle (round-trip as evaluation)

**Concept.** Back-translation is a standard MT evaluation technique: translate A→B→A and measure drift from the original. For code: translate a function/module to target language and back; measure *semantic* drift (not textual) via Strata's fact profiles — did the round-trip preserve call structure, data flow, concepts, variants? The oracle answers: "how much did this translation lose?" — computable, comparable, and directly usable as a **hallucination metric for AI transpilers** (TeTRIS showed transpiler bugs are subtle; back-translation catches semantic drift that unit tests miss).

**Connection.** TransCoder used "computational accuracy" (does it compile/run tests) — back-translation adds *structural* accuracy. LLMLIFT verifies functional equivalence for DSLs; back-translation generalizes the idea to any pair Strata supports. The semantic diff machinery exists; the missing piece is a cross-language semantic-distance metric.

**What would need to be true.** A semantic-distance function over fact profiles (how far apart are two entities' fact neighborhoods?); round-trip translation capability (I2's pipeline or external transpilers); benchmark pairs with known-good translations.

**Benefits/risks.** Benefits: first practical metric for translation quality beyond "does it compile"; catches subtle semantic drift; evaluates AI transpilers objectively; research contribution. Risks: semantic distance is itself approximate; round-trip may lose information symmetric (A→B loses X, B→A loses Y, net drift underestimates); needs I2 or external transpiler to function.

**Stages.** (a) semantic-distance metric prototype on same-language pairs (sanity check); (b) cross-language distance on known-equivalent fixtures; (c) round-trip evaluation harness; (d) publish as transpiler benchmark contribution.

**Experiment.** Take 10 known-equivalent function pairs (Python original, hand-translated Rust); compute semantic distances; check whether distance correlates with human-rated translation quality. If it doesn't, the metric needs redesign before any oracle claims.

**Speculation:** grounded experiment; the metric is the research contribution.

### I4 — False Friends Registry (the gotcha map)

**Concept.** Every bilingual community knows *false friends* — words that look identical but mean differently (English "actual" vs. Spanish "actual" = current). Programming languages are full of them: `static` (C storage class vs. Java modifier vs. Python nothing), `interface` (Java contract vs. Go implicit satisfaction vs. TS structural type), `trait` (Rust vs. Scala vs. PHP vs. Groovy — all different), `module` (everywhere, differently), `=` (assignment vs. comparison in some languages), `null`/`nil`/`None`/`undefined` semantics, `async` (Python coroutine vs. JS promise vs. Rust future), `final` (Java vs. C++ vs. Rust — three different meanings), `var` (JS dynamic vs. C# var vs. Kotlin val/var). This direction builds an **evidence-backed false-friends registry**: per language pair, the constructs that look alike but diverge semantically, with Strata facts showing the actual divergence.

**Connection.** Six frontends produce the facts; the canonical model provides the comparison frame; concept definitions provide the vocabulary. This is the cheapest, most concrete, most delightful direction in run 4 — a reference work that polyglot teams, educators, and agents would actually use.

**What would need to be true.** A false-friends schema (construct pair, languages, divergence type, evidence, severity); initial manual curation (this is inherently a knowledge artifact, not derivable); per-pair coverage.

**Benefits/risks.** Benefits: immediate utility for polyglot onboarding; agent context ("beware: `static` means different things in these two languages"); education; the registry accumulates as languages evolve. Risks: curation burden; false friends are somewhat subjective (is `interface` divergence a "false friend" or just "different feature"?); needs community input to stay current.

**Stages.** (a) schema + 50 hand-curated entries for top pairs (Python/JS/TS/Go/Rust/C); (b) `strata false-friends` query; (c) evidence attachment (Strata facts showing divergence); (d) community contribution via concept-file mechanism.

**Experiment.** Curate 20 false friends for Python↔Rust; have a bilingual developer verify each is genuinely confusing (not just technically different); measure hit rate.

**Speculation:** grounded near-term; the most accessible direction in run 4.

### I5 — Language Nests / Heritage Revival (keeping dead languages speakable)

**Concept.** Endangered languages aren't preserved by storing texts — they're preserved by *keeping them spoken*. A language nest is a space where children learn an endangered language from fluent elders. For programming languages, the "speakers" are working systems and the "fluent elders" are the engineers who remember COBOL/Fortran/VB. This direction builds **heritage infrastructure**: living frontends for dying languages, concept definitions that let modern developers *think* in the old tongue, and translation paths to modern languages as life-support — not replacement, but dialysis: the old language keeps running, translated at the boundary.

**Connection.** Run-1 D4 (digital paleontology/capsules) preserves the *interpretation*; run-2's endangered-grammars idea preserved the *grammar*; I5 adds the *community* dimension — heritage speaker programs, language nests (immersion environments), and revival workflows. Software Heritage preserves bits; COBOL communities preserve compilers; Strata could preserve *living understanding* — the ability to read, modify, and translate the dying tongue.

**What would need to be true.** Frontends for the dying languages (COBOL, Fortran, VB.NET, Perl, Tcl — most lack tree-sitter frontends); concept definitions bridging old→new vocabularies; translation paths (I2's engine at its most social); community partnerships with actual heritage communities.

**Benefits/risks.** Benefits: real cultural preservation (software heritage is a genuine field); practical (legacy systems still run critical infrastructure — COBOL in banking/insurance/government); the "language nest" framing attracts exactly the communities that need it. Risks: romanticizing obsolete technologies; maintenance burden of frontends for languages with no active communities; could become heritage-theater if not tied to real working systems.

**Stages.** (a) COBOL frontend spike (tree-sitter-cobol exists?); (b) concept definitions for COBOL→modern vocabulary; (c) language-nest pilot with one legacy community; (d) translation-path integration.

**Experiment.** Find one COBOL/legacy system still in production; interview its maintainers: "what would it mean for a tool to help you read/modify/modernize this?" Compare answers to what Strata's facts could actually provide.

**Speculation:** ambitious; the social/community dimension is what makes it different from run-1 D4's technical preservation.

### I6 — The Loss Ledger / Babel Protocol (declared-loss translation)

**Concept.** Every translation loses something. The honest translator doesn't hide the loss — they *declare* it. This direction makes **loss budgets** a first-class artifact: every translation act (human or machine) produces a loss ledger recording what was preserved formally, what was preserved dynamically, what was approximated, what was dropped, and what was gained. "How much did we lose translating this COBOL module to Java?" becomes a queryable fact with evidence. The Tower of Babel is the warning — forced universal translation produces confusion; the Rosetta Stone is the promise — declared, evidence-bounded translation produces understanding.

**Connection.** Evidence-first applied to translation: loss is not a failure to hide but a fact to record. Provenance fields already track what produced a fact; loss ledger tracks what *didn't* survive translation. Nida's formal/dynamic axis gives the vocabulary; Chomsky's warning gives the humility; the canonical model gives the accounting frame.

**What would need to be true.** A loss-ledger schema (categories of loss: type precision, idiomatic flavor, performance characteristics, error semantics, concurrency model, numeric semantics, etc.); mapping coverage sufficient to *know* what's lost (requires I1's mappings); a stance that partial translation with declared loss is valuable (it is — most real migrations are partial).

**Benefits/risks.** Benefits: makes translation honesty structural; enables "loss-aware" migration planning ("we can preserve 87% formally, 9% dynamically, 4% is lost — here's what the 4% is"); research contribution (nobody measures translation loss for code); the Babel framing gives the project a memorable ethical stance. Risks: loss categories are language-pair-specific and hard to enumerate completely; could be used to justify bad translations ("we declared the loss!"); completeness of loss accounting is unprovable — the ledger itself needs uncertainty labels.

**Stages.** (a) loss-ledger schema + 10 loss categories; (b) `strata loss-report` on fixture translation; (c) per-pair loss taxonomies; (d) integration with I2's translation plans.

**Experiment.** Take a known translation pair (Python→Rust); manually catalog what's lost; check whether Strata's fact-profile diff can *detect* the same losses automatically. If yes, loss accounting is partially automatable; if no, the ledger needs human annotation.

**Speculation:** framing is near-term; full automation is ambitious. This is the ethical/protocol layer under I2.

## 6. Idea evolution

- **Run-3 seeds revisited:**
  - *The Forge (run-3 G1)* → **Transcreation Engine (I2)**: proof-carrying change extended across languages — the ultimate "change" is becoming someone else. The pipeline (plan → execute → verify) is preserved; the domain expands.
  - *Origami catalog (run-3 G2)* → fold-types become *translation moves*; the crease pattern becomes the loss ledger's evidence; composition rules become translation-plan composition.
  - *Semantic referee (run-1 D5)* → back-translation oracle (I3) is its round-trip counterpart: the referee judges single changes; the oracle judges round-trip fidelity.
  - *Interlingua (run-2, set aside)* → **promoted to center stage**: the canonical model IS the interlingua — but for planning, not flattening. The set-aside reason ("reframe of interchange adapters") was wrong; the real insight is that interlingua works for *understanding* precisely because it doesn't pretend to be a *target*.
  - *Semantic passport (run-1, evolving)* → loss ledger (I6) is its translation counterpart: passport describes what a project IS; loss ledger describes what a translation FAILED to carry.
- **New combinations:**
  - Translation theory (Nida/Venuti/Appiah) × semantic fabric × evidence-first → I1/I2/I6.
  - Chomsky's anti-universality warning × no-universal-IR decision × pairwise mappings → the Babel resolution (the run's central insight).
  - MLIR's multi-level philosophy × Strata's semantic fabric → validation that "not universal" is a feature, not a limitation.
  - TransCoder/LLMLIFT/TeTRIS (ML translation state of art) × Strata's evidence layer → I2/I3 fill the "general-purpose, evidence-bounded, verified" middle.
  - Endangered languages (run-1/2) × translation-as-life-support → I5.
  - False friends (linguistics) × six frontends × concept definitions → I4.
- **Set aside (seeds preserved):**
  - *The Babel fish* — the dream of universal translation; Strata's honest version is pairwise/loss-declared. The fish stays in the river; the ledger keeps score.
  - *Tower of Babel* — the warning; folded into I6's framing rather than developed separately.
  - *The untranslatable museum* — curated impossibilities (Rust lifetimes→GC, Python duck typing→Java nominal); lovely but thin mechanism; noted as I1's "loss: untranslatable" category.
  - *Embassy/extraterritorial code* — foreign code with home privileges (FFI/WASM guests); overlaps LT5 boundary model.
  - *Pidgin→creole stabilization* — the canonical model as emergent language with native speakers; philosophical, no mechanism; noted.
  - *Sprachbund/areal features* — cross-language convergence tracking (async/await spreading); interesting research direction, thin product; noted.
  - *Human migration metaphor* — code immigrants, assimilation, heritage; I5's framing absorbs it.
  - *Interference/calque/translationese* — source-language grammar bleeding into target; real linguistics phenomena; I1's glosses could mark them; noted as mapping annotations.
  - *The interpreters' corps* — FFI boundary diplomats; overlaps LT5.
  - *Dead language mid-translation* — runtime dies during migration; edge case of I5; noted.
  - *Post-editing (MTPE)* — human review of machine translation; I2's pipeline IS post-editing infrastructure; folded.
  - *The Rosetta fact store* — trilingual evidence; I1's glosses are the rosetta; folded.
  - *Accent scoring* — translationese detection; thin; noted.
  - *Language death certificates* — when a language becomes untranslatable; overlaps I5's revival framing.
  - *Consecutive vs. simultaneous interpreting* — batch vs. live translation modes; I2's pipeline is consecutive; LSP glosses are simultaneous; folded.
  - *Localization* — idiomatic adaptation per ecosystem; I2's transcreation covers it.
  - *Pivot drift* — multi-hop loss accumulation; I3's back-translation measures it; folded.
  - *Exformation of translation* — facts about the translation process itself; I6's loss ledger is this; folded.
- **Return to earlier phases:** the MLIR search (Phase 2) caused a return to Phase 3 — MLIR's success *validates* the no-universal-IR decision rather than contradicting it, sharpening I2's "pairwise not universal" framing. The Nida/Chomsky material caused the loss-ledger (I6) to be promoted from "framing" to "protocol."

## 7. Research and evidence

### What the research established

- **ML code translation works partially, at function level, without guarantees.** TransCoder (NeurIPS 2020): ~90% Java→C++, ~75% C++→Java, ~69% Java→Python correctness; unsupervised, monolingual training; deprecated in favor of CodeGen; DOBF variant ~39–52% Java↔Python. *Supports I2's "partial, needs verification" framing — and shows the field's ceiling without semantic evidence.*
- **Verified lifting works for narrow DSLs; general verification is hard.** LLMLIFT (NeurIPS 2024): LLM+proof for four DSLs; formal-verification-of-transpilation survey (MDPI 2024): proof-based/symbolic/assertion approaches, non-deterministic LLM translators hard to model; TeTRIS (ACSAC 2025): "no effective techniques currently exist" for transpiler correctness fuzzing; subtle-incorrect behavior is the danger. *Supports I2/I3 — the evidence-bounded middle is genuinely unoccupied.*
- **MLIR proves multi-level > universal.** "Little builtin, everything customizable"; represents domain abstractions "all the way down to machine level"; explicitly not a source language or universal IR. *Validates Strata's no-universal-IR as architectural wisdom, not limitation — the semantic fabric is MLIR's philosophy at a different altitude.*
- **Translation theory gives the vocabulary.** Nida's formal↔dynamic equivalence (form-matching vs. effect-matching); Venuti's domestication↔foreignization (fluent-invisible vs. foreignness-visible); Appiah's thick translation (annotated); Chomsky's warning (universals ≠ point-by-point correspondence). *Gives I1/I2/I6 their conceptual scaffolding — and Chomsky's quote is the anti-Babel argument.*
- **Back-translation is established MT methodology.** Round-trip evaluation is standard in MT research; TransCoder's "computational accuracy" is its code analog; I3 upgrades it to *semantic* accuracy.

### What it did not establish

- Whether pairwise semantic mappings can reach useful coverage for real language pairs (I1/I2 — the long-tail problem).
- Whether loss can be *completely* accounted for (I6 — the ledger itself needs uncertainty labels).
- Whether back-translation distance correlates with human-perceived quality (I3 — the experiment decides).
- Whether heritage communities want Strata-mediated revival (I5 — needs the interview experiment).
- Whether "thick translation" glosses help or clutter (I1 — the comprehension experiment decides).

### Evidence vs. inference vs. speculation

- **Evidence:** all citations; observed repo state; TransCoder/LLMLIFT/TeTRIS/MLIR/Nida published results.
- **Inference:** that Strata's semantic fabric is the right substrate for pairwise translation planning; that glosses reduce misreading; that loss is partially automatable via fact-profile diffs.
- **Speculation:** every "transcreation engine," "language nest," "loss ledger" framing beyond prototype stage; all market claims; the claim that evidence-bounded translation outperforms end-to-end ML translation in trustworthiness (plausible, untested).

## 8. Risks, tradeoffs, and open questions

### Technical

- **Semantic distance across languages is the hard problem.** I3's oracle needs a metric for "how different are these two fact profiles?" — itself an approximation that needs calibration.
- **Mapping coverage is a long tail.** I1's glosses and I2's plans both depend on per-pair construct mappings; six languages = 15 pairs = combinatorial maintenance.
- **Loss accounting completeness is unprovable.** I6's ledger can only record *known* loss categories; unknown unknowns remain — the ledger needs its own uncertainty labels (honest, but less satisfying).
- **Verification of translation is harder than verification of refactoring.** G2's folds preserve behavior within a language; translation changes the language — semantic-diff-of-understanding across languages is a research problem, not an engineering one.

### Social / ethical / legal

- **Translation as power.** Who decides what "equivalent" means? A Python→Rust translation plan encodes someone's theory of both languages; marginalized language communities (COBOL maintainers, legacy heroes) could be disempowered by "expert" translation plans. I5's community-partnership requirement is the ethical guardrail.
- **Loss-ledger weaponization.** "We declared the loss" could justify bad translations; the ledger needs governance about who certifies completeness.
- **Heritage romanticism.** I5 risks aestheticizing obsolete tech; must be tied to real working systems and real communities, not museum-piece revival.
- **Transpiler liability.** I2's plans could be over-trusted; "the plan said 87% preserved" is not "87% works."

### Environmental

- **Translation compute cost.** Mass migration consumes CI/LLM compute; evidence-generation adds analysis cost. The "green" note applies.

### Open questions run 4 adds

1. **Is translation Strata's destiny or its distraction?** The docs never mention conversion; the semantic fabric was built for *understanding*, not *becoming*. Run 4 tests whether the substrate generalizes or whether translation is a different product wearing Strata's clothes.
2. **Does "no universal IR" forbid or enable translation?** Run 4's answer: it *enables* — pairwise mappings need no universal IR; the decision was prescient. But this needs to be argued, not assumed.
3. **Who owns the mappings?** Per-pair translation mappings are knowledge artifacts; community governance (like concept definitions) vs. core-team curation is an open question.
4. **Is loss a bug or a feature?** I6's framing says declared loss is honest; but some users will want zero-loss promises translation can't keep.

## 9. Possible experiments and development paths

All proposals only.

| # | Experiment/probe | Direction | Cost | What it would teach |
|---|---|---|---|---|
| J1 | Curate 20 false friends for Python↔Rust; bilingual dev verification | I4 | Low | Whether the registry is genuinely useful or just trivia |
| J2 | `strata gloss` prototype: 20–30 mappings for one pair on fixture | I1 | Low-medium | Whether interlinear glosses reduce misreading |
| J3 | Semantic-distance metric sanity check on same-language pairs | I3 | Medium | Whether cross-language distance is computable at all |
| J4 | Hand-written translation plan with loss budget for one function pair | I2/I6 | Low | Whether plans predict actual semantic differences |
| J5 | Loss-detection test: can fact-profile diff auto-detect known translation losses? | I6 | Medium | Whether loss accounting is partially automatable |
| J6 | Legacy-community interview: COBOL/Fortran maintainers on revival needs | I5 | Low (conversations) | Whether language nests serve real needs |
| J7 | Round-trip evaluation: Python→Rust→Python on 10 functions; measure drift | I3 | Medium (needs transpiler or hand-translation) | Whether back-translation catches real semantic drift |

**Dependencies:** cross-language mapping schema (I1/I2/I4); semantic-distance metric (I3); loss-ledger schema (I6); frontend coverage for target pairs (I5); execution partners (I2 far-future); LT6 temporal identity (all, for tracking translations over time).

## 10. Idea ledger (run 4)

| # | Name | Description | Origin | Status |
|---|---|---|---|---|
| 1 | Semantic Subtitles/Interlinear Gloss | Read foreign code through familiar concepts with per-construct provenance | Thick translation + Venuti foreignization | **Developed (I1)** |
| 2 | Transcreation Engine | Pairwise evidence-bounded translation planning; loss budgets; verification | Nida dynamic equivalence + run-3 forge | **Developed (I2)** |
| 3 | Back-Translation Oracle | Round-trip semantic drift as translation quality metric | MT methodology + TransCoder eval | **Developed (I3)** |
| 4 | False Friends Registry | Cross-language lookalike constructs that diverge semantically | Linguistics + six frontends | **Developed (I4)** |
| 5 | Language Nests/Heritage Revival | Living infrastructure for endangered languages; translation as life-support | Endangered languages + digital legacy | **Developed (I5)** |
| 6 | Loss Ledger/Babel Protocol | Declared-loss translation accounting; honesty as protocol | Chomsky warning + evidence-first | **Developed (I6)** |
| 7 | The Babel Fish | Universal translation device dream | Sci-fi + TransCoder | Set aside — honest version is pairwise |
| 8 | Tower of Babel | Warning against forced universal translation | Myth + Chomsky | Combined → I6 framing |
| 9 | The Untranslatable Museum | Curated impossibilities (lifetimes→GC, duck typing→nominal) | Translation studies | Set aside — I1 loss category |
| 10 | Embassy/Extraterritorial Code | Foreign code with home privileges (FFI/WASM guests) | Diplomacy + LT5 | Set aside — boundary model |
| 11 | Pidgin→Creole Lifecycle | Canonical model as emergent language with native speakers | Creole studies | Set aside — philosophical |
| 12 | Sprachbund/Areal Features | Cross-language convergence tracking (async everywhere) | Linguistic areas | Evolving — research direction |
| 13 | Human Migration Metaphor | Code immigrants, assimilation, heritage speakers | Migration studies | Combined → I5 |
| 14 | Interference/Calque/Translationese | Source-language grammar bleeding into target | Translation studies | Evolving — I1 mapping annotation |
| 15 | The Interpreters' Corps | FFI boundary diplomatic specialists | Diplomacy + LT5 | Set aside — boundary model |
| 16 | Dead Language Mid-Translation | Runtime dies during migration | Edge case + I5 | Combined → I5 |
| 17 | Post-Editing (MTPE) | Human review of machine translation | MT workflow | Combined → I2 pipeline |
| 18 | The Rosetta Fact Store | Trilingual evidence for dead languages | Rosetta Stone + I1 | Combined → I1 glosses |
| 19 | Accent Scoring | Translationese detection (foreign-sounding code) | Linguistics | Set aside — thin |
| 20 | Language Death Certificates | When a language becomes untranslatable | Ecology + I5 | Combined → I5 |
| 21 | Consecutive vs. Simultaneous | Batch vs. live translation modes | Interpretation modes | Combined → I1/I2 |
| 22 | Localization | Idiomatic adaptation per ecosystem | Localization industry | Combined → I2 transcreation |
| 23 | Pivot Drift | Multi-hop loss accumulation through relay languages | Relay interpreting | Combined → I3/I6 |
| 24 | Exformation of Translation | Facts about the translation process itself | Exformation + I6 | Combined → I6 |
| 25 | Domestication vs. Foreignization | Fluent-invisible vs. foreignness-visible translation | Venuti | Combined → I1/I2 strategy axis |
| 26 | Thick Translation | Annotated translation with notes/glosses | Appiah | Combined → I1 |
| 27 | Back-Translation | Round-trip evaluation | MT methodology | Combined → I3 |
| 28 | False Friend | Lookalike constructs that diverge | Bilingual lexicography | Combined → I4 |
| 29 | Translation Memory | Per-pair accumulated translation knowledge | TM tools | Evolving — I1/I2 infrastructure |
| 30 | Calque/Loan Translation | Source idiom literally carried into target | Linguistics | Evolving — I2 mapping type |
| 31 | Implicitation/Explicitation | Making implicit explicit (or vice versa) in translation | Translation studies | Evolving — I6 loss categories |
| 32 | Normalization | Flattening target-language variation | Translation studies | Set aside — anti-goal for Strata |
| 33 | Heritage Speaker Programs | Community-driven language revival | I5 + sociolinguistics | Combined → I5 |
| 34 | Language Nest | Immersion environment for endangered language | I5 + education | Combined → I5 |
| 35 | The Sommelier of Translation | Pairing source-target languages by translatability | Gastronomy + I2 | Set aside — cute |
| 36 | Creole Children | Native speakers of the canonical model (agents?) | Creole studies | Speculative — philosophical |
| 37 | Interlinear Gloss Facts | Morpheme-level provenance for translated constructs | Linguistics + I1 | Combined → I1 |
| 38 | Loss Budget Schema | Per-translation declared information loss | I6 + Nida | Combined → I6 |
| 39 | Verification asymmetry | Translation verification harder than refactoring verification | Formal methods | Combined → I2 risk |
| 40 | The Honest Translator | Brand: translation with declared loss, never conquest | I6 + project ethos | Combined → all |

## 11. Closing synthesis

### What run 4 adds to the four-run arc

Runs 1–3 built the arc: understand → remember → act. Run 4 asks what "act" means when the act is *becoming someone else*. The answer resolved into a coherent philosophy:

- **Strata's no-universal-IR decision is translation's license, not its barrier.** Chomsky warned that universals don't imply point-by-point correspondence; Strata's pairwise, evidence-bounded mappings are the engineering answer. MLIR proved the same lesson in compiler infrastructure: multi-level beats universal.
- **The field has a gap exactly Strata-shaped.** TransCoder does partial ML translation without guarantees; LLMLIFT verifies narrow DSLs; TeTRIS fuzzes for bugs; nobody does *evidence-bounded translation planning with declared loss* for general-purpose languages. I2's plan→execute→verify pipeline occupies it.
- **"Subtitles, not dubbing" is the near-term gift.** I1's interlinear gloss — reading foreign code through familiar concepts with per-construct provenance — is the most accessible, most delightful, most immediately useful direction in run 4, and it requires no translation at all: just mappings and a gloss renderer.
- **Loss is the honest category.** I6's loss ledger makes "what couldn't be carried" a first-class fact — the translation equivalent of run-1's "unknown is a result." Every Strata principle finds its translation analog.
- **Heritage revival is the social dimension.** I5 connects the technical substrate to real communities keeping dead languages alive — the human stakes that make translation more than engineering.

### The four-run meta-arc

Across four runs, Strata's far-future resolved into a complete shape:

1. **Understand** (run 1): evidence, provenance, unknowns, calibration.
2. **Remember** (run 2): memory, intent, self-model, ecology.
3. **Act** (run 3): proof-carrying change, folds, spec-drift.
4. **Become** (run 4): translate, gloss, revive — code crossing languages with declared loss.

The arc suggests Strata's deepest potential is a **complete lifecycle for software understanding**: it reads code honestly, remembers what it learned, changes code with evidence, and moves code between languages without pretending nothing was lost. The Tower of Babel warns that the last step is hubris; Strata's answer is that translation, done honestly, is not conquest — it's the most evidence-first act possible.

### What to keep in view

1. **I1 (subtitles) is the sleeper near-term pick.** Cheapest to prototype, most immediately useful, and it builds the mapping infrastructure I2/I3/I6 all need. The gloss renderer is a forcing function for the cross-language mapping schema.
2. **I4 (false friends) is the free win.** A curated knowledge artifact requiring no new infrastructure; polyglot teams would use it tomorrow; it also forces the mapping schema's first real content.
3. **The Babel resolution is the philosophical core.** "No universal IR" forbids nothing here — it *requires* the honest approach. This argument should be made explicit in the architecture docs if translation ever becomes a goal.
4. **I2's plan→execute→verify split is the honest version of what ML translation attempts end-to-end.** Strata doesn't need to generate target code to be the translation layer — it needs to *plan, verify, and account* for translation acts whether human, LLM, or transpiler performs them.
5. **I5's community dimension is the ethical guardrail.** Translation without the heritage communities is extraction; with them, it's revival. The interview experiment decides whether this is real or romantic.
6. **The recursion completes.** Run 4's meta-lesson: Strata's far-future isn't more capabilities — it's the *same* capability applied to ever-wider domains. Evidence for understanding; evidence for memory; evidence for change; evidence for translation. The substrate doesn't care what it's pointed at — that's what makes it infrastructure.

### Handoff notes

- **What was done:** fourth full dreaming run; new report at `docs/reports/project-dreaming-far-future-2026-12-09-run-4.md`. Read-only inspection plus git state check (HEAD unchanged). Only `docs/` written; no code executed.
- **What was inspected:** all run-1/2/3 materials; repo confirmed unchanged since run 2.
- **What remains:** all six developed directions are proposals. Cheapest probes: J1 (false friends curation), J4 (loss-budget plan), J2 (gloss prototype) — all fixture-testable.
- **Where to look:** run-1 (epistemic), run-2 (organism), run-3 (forge), this report (translator); `decisions/no-universal-ir.md` for the architectural context; LT5 boundary model for the FFI/embassy connections.
- **Uncertainty:** whether translation is Strata's destiny or distraction is genuinely open; the docs' silence on conversion may be deliberate; all market claims are inference; per-pair mapping coverage is the long-tail unknown.

---

*Fourth exploration artifact. Same disclaimer: ideas are not commitments, horizons are not schedules, "developed" indicates depth of reasoning, not readiness. This run's directions carry the highest strategic risk of all four — translation is a different product category, and Strata's docs have deliberately not gone there.*

**Last updated:** 2026-12-09
