# Vertical-slice fixture

A small synthetic project used by Strata's Phase 1 vertical slice. It has
two languages (Rust + Python), a Makefile build with a code-generation step
(`codegen/` produces `app/src/gen.rs`), and a cross-language workflow:

    data/records.csv -> Rust transform -> JSON lines -> Python report

Build it with `make` (or `make PROFILE=debug` for the debug variant).
