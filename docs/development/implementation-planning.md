# Implementation Planning

This document provides a template for planning implementation tasks. It is process guidance; implementation state is tracked in `project-status.md`.

## Planning template

Use this template when planning implementation work. Adapt it to the task—don't fill out every section if it's not relevant.

### 1. Task description

**What is being implemented?**
[Brief description of the feature or change]

**Acceptance criteria:**
- [ ] Criterion 1
- [ ] Criterion 2
- [ ] Criterion 3

**Task type:**
- [ ] New feature
- [ ] Bug fix
- [ ] Refactoring
- [ ] Infrastructure
- [ ] Documentation
- [ ] Other: _______

### 2. Context and dependencies

**Why is this needed?**
[Context and motivation]

**What depends on this?**
[Other work that depends on this task]

**What does this depend on?**
[Prerequisites or blocking work]

**Related decisions:**
[Link to relevant decision records]

### 3. Current state

**What exists today?**
[Description of current implementation or lack thereof]

**What is proposed?**
[Reference to architecture docs or technical blueprint]

**What needs to change?**
[Specific files, areas, or subsystems that will change]

### 4. Design approach

**High-level approach:**
[Description of the implementation strategy]

**Alternatives considered:**
- Alternative 1: [description] — [pros/cons]
- Alternative 2: [description] — [pros/cons]

**Chosen approach and rationale:**
[Why this approach was chosen]

**Risks and unknowns:**
- Risk 1: [description] — [mitigation]
- Risk 2: [description] — [mitigation]

### 5. Implementation breakdown

**Step 1:** [Description]
- Files to modify: [list]
- New files to create: [list]
- Tests to write: [description]

**Step 2:** [Description]
- Files to modify: [list]
- New files to create: [list]
- Tests to write: [description]

[Continue as needed]

### 6. Testing plan

**Unit tests:**
- Test case 1: [description]
- Test case 2: [description]

**Integration tests:**
- Test case 1: [description]
- Test case 2: [description]

**Manual verification:**
- [ ] Verify X works as expected
- [ ] Verify Y handles edge case Z

**Performance considerations:**
[Any performance tests or benchmarks needed]

### 7. Documentation updates

**Documentation to update:**
- [ ] `project-status.md` — [what to update]
- [ ] `repository-map.md` — [what to update]
- [ ] Architecture docs — [which docs, what to update]
- [ ] Decision records — [create or update which record]
- [ ] Other: _______

**New documentation to create:**
- [ ] [Document name] — [purpose]

### 8. Verification steps

**Commands to run:**
```bash
# Build
[command]

# Test
[command]

# Lint/typecheck
[command]
```

**Manual checks:**
- [ ] Check 1
- [ ] Check 2

### 9. Rollback plan

If something goes wrong:
- What changes need to be reverted?
- Are there data migrations to reverse?
- Are there external systems to update?

### 10. Success criteria

The task is complete when:
- [ ] All acceptance criteria are met
- [ ] All tests pass
- [ ] Documentation is updated
- [ ] Code is reviewed (if applicable)
- [ ] Verification steps are completed

## Planning principles

1. **Start small:** Break large tasks into small, verifiable increments
2. **Identify risks early:** Call out unknowns and dependencies
3. **Plan verification:** Know how you'll test before you implement
4. **Document decisions:** If you make architectural choices, create decision records
5. **Update docs as you go:** Don't leave documentation for the end

## Example: Planning a language frontend

Here's an example of how this template might be used for implementing a language frontend:

### Task description
Implement a Tier 2 Python frontend with local semantics.

### Acceptance criteria
- [ ] Can parse Python files and build an AST
- [ ] Can resolve symbols within a module
- [ ] Can extract import dependencies
- [ ] Can identify basic type information from annotations
- [ ] Handles common Python syntax errors gracefully
- [ ] Has a test suite with positive and negative cases

### Context and dependencies
- Depends on: Source model representation (needs to be designed first)
- Related decisions: [`frontend-model.md`](../architecture/frontend-model.md)
- Dependencies: Tree-sitter Python grammar (or alternative parser)

### Design approach
Use Tree-sitter for syntax parsing (Tier 1), then build a simple name resolver for local semantics (Tier 2). Focus on intra-module resolution first; cross-module resolution can be Tier 3.

### Implementation breakdown
**Step 1:** Set up project structure for Python frontend
- Create `frontends/python/` directory
- Add Cargo.toml entries for Python frontend crate
- Write basic skeleton code

**Step 2:** Integrate Tree-sitter Python parser
- Add tree-sitter dependency
- Implement parsing from source to AST
- Map tree-sitter nodes to internal source model

**Step 3:** Implement local name resolution
- Build symbol table for module
- Resolve references within module
- Extract import statements

**Step 4:** Add basic type extraction
- Parse type annotations
- Represent types in semantic model
- Handle missing annotations gracefully

**Step 5:** Write tests
- Parser tests (valid and invalid syntax)
- Name resolution tests
- Type extraction tests
- Error recovery tests

### Testing plan
- Unit tests for each component
- Integration tests parsing real Python files
- Comparison against Python interpreter for basic cases

### Documentation updates
- Update `project-status.md` to reflect Python frontend at Tier 2
- Update `repository-map.md` with Python frontend structure
- Create decision record if Tree-sitter vs. alternative parser needs justification

## Related documentation

- [`lifecycle.md`](lifecycle.md) — Overall development lifecycle
- [`implementation-roadmap.md`](implementation-roadmap.md) — Suggested implementation sequence
- [`testing.md`](testing.md) — Testing expectations

## Evidence basis

This document is based on software development best practices. It is a planning template; implementation state is tracked in `project-status.md` and the roadmap.

## Last updated

2026-12-06
