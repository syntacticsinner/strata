# Vertical-slice fixture

A small synthetic project used by Strata's Phase 1 vertical slice. It has
two languages (Rust + Python), a Makefile build with a code-generation step
(`codegen/` produces `app/src/gen.rs`), and a cross-language workflow:

    data/records.csv -> Rust transform -> JSON lines -> Python report

Build it with `make` (or `make PROFILE=debug` for the debug variant).

This is revision 2 of the fixture, pinned for semantic-diff tests
(roadmap item 1.10). Compared to `vertical-slice/` it adds
`transform_records`, a `punctuation` parameter on `format_name`, a
`summarize` function and `verbose` parameter in `report.py`, and renames
the transform output to `build/records.jsonl`.
