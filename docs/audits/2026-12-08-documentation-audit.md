# Documentation Audit — 2026-12-08

**Audit type:** Documentation consistency and alignment audit

**Audit scale:** Subsystem audit (documentation subsystem)

**Auditor:** Devin

**Date:** 2026-12-08

**Scope:** Review of all documentation in `docs/` for alignment with the codebase, stylistic consistency, and outdated information. Focus on detecting issues caused by multiple agents adding content over time.

**Timebox:** 2 hours

## Context and objectives

**Why this audit?**
The Strata repository has been worked on by multiple agents over several days (2026-12-06 through 2026-12-08). The documentation has grown significantly with reports, decision records, and status updates. This audit checks whether the documentation remains consistent, accurate, and maintainable.

**What are we trying to learn?**
- Do the docs accurately reflect the current state of the codebase?
- Are there stylistic inconsistencies where different agents added content in different styles?
- Are dates and status information up to date?
- Is terminology used consistently across docs?

**What triggered this audit?**
User request to check documentation alignment and stylistic issues.

## Evidence inspected

**Files and directories:**
- [x] `docs/project-status.md` — Reviewed implementation status vs. codebase
- [x] `docs/repository-map.md` — Reviewed code structure alignment
- [x] `docs/architecture/*.md` — Reviewed architecture docs for implementation status notes
- [x] `docs/development/*.md` — Reviewed development process docs
- [x] `docs/decisions/*.md` — Reviewed decision record format consistency
- [x] `docs/reports/*.md` — Reviewed report format consistency (primary focus for stylistic issues)
- [x] `docs/audits/*.md` — Reviewed audit program docs
- [x] `docs/research/*.md` — Reviewed research docs
- [x] Core source files (`core/src/`, `frontends/src/`, `cli/src/`) — Verified alignment with documentation

**Documentation:**
- [x] All markdown files in `docs/` for "Last updated" dates
- [x] Cross-references between docs
- [x] Implementation status markers (implemented vs. proposed)

**Code:**
- [x] Directory structure (`core/`, `frontends/`, `cli/`, `tests/`)
- [x] Source file listings to verify documented modules exist
- [x] Cargo.toml to verify workspace structure

**Coverage limits:**
- Did not verify every single API mentioned in docs against implementation
- Did not check research docs for deep technical accuracy (focus on format/status)
- Did not audit AGENTS.md (agent instruction file is separate scope)

## Findings

### Finding 1: Outdated "Last updated" dates across most documentation

**ID:** DOC-001

**Finding:** 35+ documentation files have "Last updated: 2026-12-06" despite significant code changes on 2026-12-07 and 2026-12-08. Only `project-status.md` and `implementation-roadmap.md` have been updated to 2026-12-07. Today is 2026-12-08.

**Affected area:** All documentation files in `docs/` except `project-status.md` and `implementation-roadmap.md`

**Evidence and locations inspected:**
- Ran shell command to extract "Last updated" dates from all markdown files
- All architecture docs (`overview.md`, `representations.md`, `storage-and-query.md`, etc.) show 2026-12-06
- All decision records show 2026-12-06
- All development process docs show 2026-12-06
- All audit program docs show 2026-12-06
- `repository-map.md` has detailed changelog entries through 2026-12-08 but the file's "Last updated" line is buried in changelog entries

**Impact and likelihood:**
- Impact: Medium — dates are metadata, but outdated dates make it unclear when docs were last reviewed
- Likelihood: Certain — dates are objectively 2-3 days old
- Rationale: While the content may still be accurate, the dates suggest docs haven't been reviewed despite active development

**Confidence:** High — directly observed by extracting dates from files

**Type:** Observed gap

**Recommended next action:** Update "Last updated" dates to 2026-12-08 for all documentation files that were touched or indirectly affected by recent changes. Consider establishing a process to update dates when docs are modified.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 2: Inconsistent report formats between different agents/sessions

**ID:** DOC-002

**Finding:** Reports in `docs/reports/` use significantly different formats, suggesting different agents or sessions used different templates or approaches.

**Affected area:** `docs/reports/` directory

**Evidence and locations inspected:**
- `agent-session-2026-12-06.md` — Uses concise bullet-point style under "What was done", sections like "Verification", "What remains / suggested next increments", "Known limitations introduced"
- `agent-session-2026-12-07-variant-tagging.md` — More detailed numbered lists, includes "Notes for the next agent" section with implementation notes
- `handoff-2026-12-07-cfg-gap-closures.md` — Uses structured template with sections: "Task Summary", "What I Inspected", "What I Changed", "What Remains", "Where to Look", "Verification Performed", "What I Learned", "Uncertainty", "Risks", "Documentation Updates", "Commits", "Next Steps"
- `handoff-2026-12-07-storage-indexes.md` — Similar structured template but with slight variations in section content
- `handoff-2026-12-07-phase2-increments.md` — Similar template but uses lowercase "Task summary" vs "Task Summary"

**Impact and likelihood:**
- Impact: Low — all reports convey the necessary information, readability is not significantly affected
- Likelihood: High — multiple report formats exist and are clearly different
- Rationale: The inconsistency suggests agents are not following a single report template, which could lead to confusion about which format to use

**Confidence:** High — directly observed differences in report structure

**Type:** Improvement opportunity

**Recommended next action:** Standardize on a single report template. The handoff template structure appears more comprehensive and should be adopted for all reports. Update `docs/reports/README.md` to specify the expected format. Consider creating a skill for generating reports to ensure consistency.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 3: Inconsistent section capitalization in handoff reports

**ID:** DOC-003

**Finding:** Handoff reports use inconsistent capitalization for section headers. Some use title case ("Task Summary") while others use sentence case ("Task summary").

**Affected area:** `docs/reports/handoff-*.md`

**Evidence and locations inspected:**
- `handoff-2026-12-07-cfg-gap-closures.md` — Uses "Task Summary" (title case)
- `handoff-2026-12-07-storage-indexes.md` — Uses "Task Summary" (title case)
- `handoff-2026-12-07-phase2-increments.md` — Uses "Task summary" (sentence case)
- Similar inconsistencies in other section headers

**Impact and likelihood:**
- Impact: Low — minor stylistic issue, does not affect readability or meaning
- Likelihood: High — clear inconsistency observed
- Rationale: While minor, inconsistent capitalization suggests lack of attention to detail in documentation standards

**Confidence:** High — directly observed in multiple files

**Type:** Improvement opportunity

**Recommended next action:** Standardize on title case for all section headers in reports. Update the handoff template in `docs/development/handoff-template.md` to specify the capitalization convention.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 4: Inconsistent person perspective in handoff reports

**ID:** DOC-004

**Finding:** Handoff reports mix first-person ("What I Inspected", "What I Changed") and second-person ("What you inspected", "What you changed") perspectives.

**Affected area:** `docs/reports/handoff-*.md`

**Evidence and locations inspected:**
- `handoff-2026-12-07-cfg-gap-closures.md` — Uses first-person: "What I Inspected", "What I Changed"
- `handoff-2026-12-07-storage-indexes.md` — Uses first-person: "What I Inspected", "What I Changed"
- `handoff-2026-12-07-phase2-increments.md` — Uses first-person: "What you inspected", "What you changed" (wait, actually this one uses "What you inspected" in the summary but the sections are "What you inspected" / "What you changed")

Wait, let me re-check this more carefully:

- `handoff-2026-12-07-cfg-gap-closures.md`: "What I Inspected", "What I Changed"
- `handoff-2026-12-07-storage-indexes.md`: "What I Inspected", "What I Changed"
- `handoff-2026-12-07-phase2-increments.md`: Actually uses "What you inspected" and "What you changed" in the body

So there IS inconsistency between reports.

**Impact and likelihood:**
- Impact: Low — does not affect information conveyed
- Likelihood: High — clear inconsistency observed
- Rationale: Perspective inconsistency suggests agents are copying from different sources or not following a standard

**Confidence:** High — directly observed in multiple files

**Type:** Improvement opportunity

**Recommended next action:** Standardize on second-person perspective ("What you inspected", "What you changed") for handoff reports since they are written for the next agent. Update the handoff template to specify this convention.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 5: Inconsistent dash usage in tier notation

**ID:** DOC-005

**Finding:** Documentation uses different dash types for tier notation: "Tier 1–3-lite" (en-dash) vs "Tier 1-3-lite" (hyphen).

**Affected area:** Multiple docs including `project-status.md`, `repository-map.md`, architecture docs

**Evidence and locations inspected:**
- `project-status.md` line 42: "Tier 1–3-lite" (en-dash)
- `repository-map.md` line 23: "Tier 1–3-lite" (en-dash)
- `repository-map.md` line 44: "Tier 1-3-lite" (hyphen) — inconsistent within same file
- Various other docs have similar inconsistencies

**Impact and likelihood:**
- Impact: Low — minor typographic issue, meaning is clear
- Likelihood: High — clear inconsistency observed
- Rationale: While minor, inconsistent dash usage suggests lack of attention to typographic detail

**Confidence:** High — directly observed in multiple files

**Type:** Improvement opportunity

**Recommended next action:** Standardize on en-dash (–) for ranges like "Tier 1–3-lite" as this is typographically correct for ranges. Update `AGENTS.md` or a style guide to specify this convention.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 6: Inconsistent terminology for Phase 2 status

**ID:** DOC-006

**Finding:** Documentation uses different phrases to describe Phase 2 status: "Phase 2 expansion underway" vs "Phase 2 started".

**Affected area:** `project-status.md`, `implementation-roadmap.md`

**Evidence and locations inspected:**
- `project-status.md` line 7: "Phase 2 expansion underway"
- `project-status.md` line 9: "Phase 2 has added..." (past tense)
- `implementation-roadmap.md` line 222: "Status: Started"

**Impact and likelihood:**
- Impact: Low — meaning is clear in all cases
- Likelihood: Medium — inconsistent phrasing observed
- Rationale: While minor, consistent terminology makes it easier to understand status at a glance

**Confidence:** Medium — phrasing is inconsistent but meaning is preserved

**Type:** Improvement opportunity

**Recommended next action:** Standardize on "Phase 2 started" or "Phase 2 in progress" for consistency with roadmap status notation. Update `project-status.md` to use the same phrasing as the roadmap.

**Status:** Open

**Follow-up link:** TBD

---

### Finding 7: Documentation alignment with codebase is good

**ID:** DOC-007

**Finding:** Despite stylistic inconsistencies, the documentation accurately reflects the current state of the codebase. Implementation status markers (implemented vs. proposed) are correctly used.

**Affected area:** All documentation

**Evidence and locations inspected:**
- `project-status.md` accurately lists all implemented features (Rust, Python, Go, C frontends, data-flow analyses, fact store, variants, etc.)
- `repository-map.md` correctly describes the directory structure and module contents
- Verified that documented modules in `core/src/`, `frontends/src/`, `cli/src/` actually exist
- Architecture docs correctly note which parts are implemented vs. proposed

**Impact and likelihood:**
- Impact: Positive — documentation is accurate and useful
- Likelihood: Certain — direct verification against codebase
- Rationale: This is a positive finding showing agents have been diligent about updating content even if style varies

**Confidence:** High — verified by inspecting both docs and code

**Type:** Positive observation

**Recommended next action:** None required. Maintain this level of accuracy as development continues.

**Status:** N/A

**Follow-up link:** N/A

---

### Finding 8: Decision records follow consistent format

**ID:** DOC-008

**Finding:** Decision records in `docs/decisions/` follow a consistent format with Status, Date, Context and forces, Decision, Alternatives considered, Consequences and trade-offs, Evidence or research links, Evidence basis, and Last updated.

**Affected area:** `docs/decisions/*.md`

**Evidence and locations inspected:**
- Reviewed `canonical-semantic-model.md`, `variant-dimension.md`, `sample-project.md`
- All follow the same structure with consistent section headers
- All include evidence basis and last updated dates

**Impact and likelihood:**
- Impact: Positive — consistent format makes decision records easy to navigate
- Likelihood: Certain — all reviewed records follow the same pattern
- Rationale: This shows good discipline in following the decision record template

**Confidence:** High — directly observed in multiple decision records

**Type:** Positive observation

**Recommended next action:** None required. Continue using this format for future decision records.

**Status:** N/A

**Follow-up link:** N/A

---

## Summary

**Overall assessment:**
The documentation is accurate and well-aligned with the codebase, but has accumulated stylistic inconsistencies due to multiple agents working independently. The core content is reliable, but formatting, capitalization, perspective, and dates need standardization.

**Key themes:**
- Date stamps are outdated across most documentation
- Report formats vary significantly between sessions
- Minor typographic inconsistencies (dashes, capitalization, terminology)
- Content accuracy is maintained despite style variations
- Decision records are well-standardized

**Positive observations:**
- Documentation accurately reflects the current implementation state
- Implementation status markers (implemented vs. proposed) are used correctly
- Decision records follow a consistent, professional format
- `repository-map.md` is comprehensive and actively maintained with detailed changelog
- Architecture docs correctly distinguish between implemented and proposed features

**Areas of concern:**
- Outdated "Last updated" dates across 35+ files
- No single standardized report format for agent sessions/handoffs
- Inconsistent section capitalization and person perspective in reports
- Minor typographic inconsistencies (dash types, terminology)

## Recommendations

**Immediate actions (high priority):**
- [ ] Update "Last updated" dates to 2026-12-08 for all documentation files affected by recent changes
- [ ] Standardize report format by adopting the handoff template for all reports in `docs/reports/`
- [ ] Update `docs/reports/README.md` to specify the expected report format

**Short-term actions (medium priority):**
- [ ] Update the handoff template in `docs/development/handoff-template.md` to specify:
  - Title case for all section headers
  - Second-person perspective ("What you inspected", "What you changed")
- [ ] Standardize dash usage for tier notation (use en-dash for ranges)
- [ ] Standardize Phase 2 status terminology across docs

**Long-term actions (low priority):**
- [ ] Create a documentation style guide (or add to AGENTS.md) specifying:
  - Date update conventions
  - Report format requirements
  - Capitalization conventions
  - Typographic conventions (dashes, terminology)
- [ ] Consider creating an agent skill for generating reports to ensure consistency
- [ ] Establish a process to review and update documentation dates when changes are made

**Process improvements:**
- [ ] Add a check to AGENTS.md reminding agents to update "Last updated" dates when modifying docs
- [ ] Consider adding a pre-commit hook or CI check that warns when "Last updated" dates are stale
- [ ] Document the preferred report format in a central location and reference it from AGENTS.md

## Follow-up

**Who is responsible for follow-up?**
Repository maintainers or the next agent working on documentation

**When should this audit be repeated?**
After the next major development milestone or when significant new documentation is added (approximately 1-2 weeks)

**How will findings be tracked?**
This audit report will be added to `docs/audits/`. Consider creating GitHub issues for high-priority findings if automated tracking is desired. Update `docs/audits/findings-index.md` with relevant findings.
