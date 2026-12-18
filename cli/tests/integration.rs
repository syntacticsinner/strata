//! Integration tests for the Phase 1 vertical slice (roadmap 1.11).
//!
//! These exercise real components end-to-end against
//! `tests/fixtures/vertical-slice/` — no mocks — covering the pipeline:
//! scan -> build model -> generated artifacts -> symbols -> dataflow ->
//! concept classification -> concept-to-code query -> semantic diff ->
//! fact store. Positive, negative, and ambiguous cases are asserted where
//! the fixture provides them (see `docs/development/testing.md`).

use std::path::{Path, PathBuf};

use strata_cli::{analyze, concepts, diff};
use strata_core::build;
use strata_core::concepts::{QueryFilter, Verdict};
use strata_core::dataflow::{available_definitions, reaching_definitions};
use strata_core::fact_store::{Fact, FactStore};
use strata_core::scan::{self, Language};
use strata_core::variant::Variant;
use strata_frontends::c::CFile;
use strata_frontends::model::SymbolKind;
use strata_frontends::rust::{cfg::function_graphs, RustFile};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(rel)
}

fn vs() -> PathBuf {
    fixture("vertical-slice")
}

#[test]
fn vertical_slice_pipeline_end_to_end() {
    // 1. Repository scan: two languages inventoried.
    let repo = scan::scan_repository(&vs()).unwrap();
    assert!(repo.files_with_language(Language::Rust).count() >= 3);
    assert!(repo
        .files_with_language(Language::Python)
        .any(|f| f.path == "scripts/report.py"));

    // 2. Build model: Makefile parses into the expected stage targets.
    let model = build::parse_makefile(&vs().join("Makefile")).unwrap();
    for target in ["codegen", "build", "transform", "report"] {
        assert!(
            model.targets.contains_key(target),
            "missing target {target}"
        );
    }

    // 3. Generated artifacts: codegen produces app/src/gen.rs via sed.
    assert!(model
        .generated_artifacts
        .iter()
        .any(|a| a.output_path == Path::new("app/src/gen.rs")));

    // 4. Frontend symbols with signatures.
    let lib = RustFile::parse(&vs().join("app/src/lib.rs")).unwrap();
    let transform = lib
        .symbols()
        .into_iter()
        .find(|s| s.name == "transform_record")
        .expect("transform_record symbol");
    assert_eq!(transform.kind, SymbolKind::Function);
    assert_eq!(transform.signature, "(line: &str) -> Option<String>");

    // 5. Data-flow: reaching definitions exist for the transform function.
    let graphs = function_graphs(&lib);
    let results: Vec<_> = graphs.iter().flat_map(reaching_definitions).collect();
    assert!(!results.is_empty(), "expected reaching-definition results");
    let avail: Vec<_> = graphs.iter().flat_map(available_definitions).collect();
    assert!(
        avail.iter().any(|b| !b.available_out.is_empty()),
        "expected available-definition results"
    );

    // 6. Concepts: classification produces all three verdicts.
    let (classifications, _) = concepts::classify_repository(
        &vs(),
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    let verdicts: Vec<Verdict> = classifications.iter().map(|c| c.verdict).collect();
    assert!(verdicts.contains(&Verdict::Match));
    assert!(verdicts.contains(&Verdict::Candidate));
    assert!(verdicts.contains(&Verdict::Rejected));

    // 7. Query: concept -> source location navigation.
    let hits = concepts::query_repository(
        &vs(),
        &QueryFilter {
            concept: Some("data-transformer".to_string()),
            verdict: Some(Verdict::Match),
            entity_kind: Some("function".to_string()),
        },
        &strata_core::concepts::builtin_definitions(),
        None,
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits
        .iter()
        .all(|h| h.location.as_ref().unwrap().file.ends_with(".rs")
            || h.location.as_ref().unwrap().file.ends_with(".py")));

    // 8. Semantic diff against the pinned second revision.
    let diff = diff::diff_directories(&vs(), &fixture("vertical-slice-r2")).unwrap();
    assert!(diff.summary.added > 0);
    assert!(diff.summary.modified > 0);
    assert!(diff
        .changes
        .iter()
        .any(|c| c.id.contains("transform_records")));
}

#[test]
fn concept_verdicts_cover_positive_negative_and_ambiguous() {
    let (classifications, _) = concepts::classify_repository(
        &vs(),
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    let by_id = |id: &str| {
        classifications
            .iter()
            .find(|c| c.entity.id == id)
            .unwrap_or_else(|| panic!("missing classification for {id}"))
    };

    // Positive: the pipeline transformer is a confident match.
    assert_eq!(
        by_id("function:app/src/lib.rs::transform_record").verdict,
        Verdict::Match
    );
    // Negative: the binary entry point is glue, not a transformer.
    assert_eq!(
        by_id("function:app/src/main.rs::main").verdict,
        Verdict::Rejected
    );
    // Ambiguous: a formatting helper has the role signal but no pipeline
    // or IO evidence — the definition's uncertainty is surfaced honestly.
    assert_eq!(
        by_id("function:app/src/format.rs::format_name").verdict,
        Verdict::Candidate
    );
}

#[test]
fn fact_store_persists_pipeline_outputs() {
    let store = FactStore::open(Path::new(":memory:")).unwrap();

    // Persist real classifications from the fixture.
    let (classifications, entity_variants) = concepts::classify_repository(
        &vs(),
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert!(!classifications.is_empty());
    concepts::store_classifications(
        &store,
        &classifications,
        &Variant::agnostic(),
        &entity_variants,
        None,
        &vs(),
    )
    .unwrap();
    let stored = store.query_by_type("concept_classification").unwrap();
    assert_eq!(stored.len(), classifications.len());
    assert!(stored.iter().all(|f| matches!(
        f,
        Fact::ConceptClassification { verdict, .. } if verdict == "match"
            || verdict == "candidate"
            || verdict == "rejected"
    )));
}

#[test]
fn concept_facts_replace_on_rerun() {
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    let (classifications, entity_variants) = concepts::classify_repository(
        &vs(),
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();

    concepts::store_classifications(
        &store,
        &classifications,
        &Variant::agnostic(),
        &entity_variants,
        None,
        &vs(),
    )
    .unwrap();
    let first = store.query_by_type("concept_classification").unwrap().len();
    assert_eq!(first, classifications.len());

    // Rerunning on the same scope replaces facts instead of duplicating.
    concepts::store_classifications(
        &store,
        &classifications,
        &Variant::agnostic(),
        &entity_variants,
        None,
        &vs(),
    )
    .unwrap();
    let second = store.query_by_type("concept_classification").unwrap().len();
    assert_eq!(second, first);

    // A different repository scope coexists: its facts are not invalidated.
    let other = fixture("vertical-slice-r2");
    let (other_cs, other_ev) = concepts::classify_repository(
        &other,
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    concepts::store_classifications(
        &store,
        &other_cs,
        &Variant::agnostic(),
        &other_ev,
        None,
        &other,
    )
    .unwrap();
    let total = store.query_by_type("concept_classification").unwrap().len();
    assert_eq!(total, first + other_cs.len());
}

#[test]
fn call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    // Positive: the cross-file `crate::format::format_name` call resolves.
    let graph = calls::build_call_graph(&vs().join("app/src/lib.rs")).unwrap();
    let resolved: Vec<_> = graph.resolved().collect();
    assert_eq!(resolved.len(), 1);
    assert!(resolved[0].caller.ends_with("lib.rs::transform_record"));
    assert!(resolved[0]
        .callee
        .as_deref()
        .unwrap()
        .ends_with("format.rs::format_name"));

    // Negative/ambiguous: std-lib and method calls stay unresolved rather
    // than being guessed.
    let main_graph = calls::build_call_graph(&vs().join("app/src/main.rs")).unwrap();
    assert!(main_graph.resolved().next().is_none());
    assert!(main_graph
        .unresolved()
        .any(|e| e.callee_text == "vertical_slice::transform_record"));

    // Traversal: callers_of finds the resolved caller by entity suffix.
    let callers = graph.callers_of("format_name");
    assert_eq!(callers.len(), 1);

    // Persistence: edges round-trip through the fact store.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &vs().join("app/src/lib.rs"),
        &vs(),
        &graph,
        "rust-call-graph",
        calls::CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    let facts = store.query_by_type("call_edge").unwrap();
    assert_eq!(facts.len(), graph.edges.len());
    assert!(facts.iter().any(|f| matches!(
        f,
        Fact::CallEdge { callee: Some(c), .. } if c.ends_with("format_name")
    )));
}

#[test]
fn call_edge_storage_is_replace_on_rerun() {
    use strata_cli::calls;

    // Roadmap 2.3 incremental invalidation: storing the same graph twice
    // replaces prior facts instead of accumulating duplicates.
    let root = vs().join("app/src/lib.rs");
    let graph = calls::build_call_graph(&root).unwrap();
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    for _ in 0..2 {
        calls::store_call_edges(
            &store,
            &root,
            &vs(),
            &graph,
            "rust-call-graph",
            calls::CALL_GRAPH_ASSUMPTIONS,
            &Variant::agnostic(),
            None,
        )
        .unwrap();
    }
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn c_frontend_fixture_end_to_end() {
    let root = fixture("c-sample");

    // Scan: .c and .h files are inventoried as C.
    let repo = scan::scan_repository(&root).unwrap();
    assert_eq!(repo.files_with_language(Language::C).count(), 3);

    // Symbols: functions, a struct tag, macros, and a prototype.
    let main = CFile::parse(&root.join("src/main.c")).unwrap();
    let symbols = main.symbols();
    let main_fn = symbols
        .iter()
        .find(|s| s.kind == SymbolKind::Function && s.name == "main")
        .expect("main function");
    assert_eq!(main_fn.signature, "int (void)");

    // Concepts/diff consume the canonical semantic model for C files.
    let (classifications, _) = concepts::classify_repository(
        &root,
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert!(classifications
        .iter()
        .any(|c| c.entity.id == "function:src/main.c::main"));
    assert!(classifications
        .iter()
        .any(|c| c.entity.id == "function:src/transform.c::transform_record"));
}

#[test]
fn cpp_frontend_fixture_end_to_end() {
    use strata_frontends::cpp::cfg::function_graphs_with_variants;
    use strata_frontends::cpp::CppFile;

    let root = fixture("cpp-sample");

    // Scan: .cpp files are inventoried as C++ (`.h` stays C).
    let repo = scan::scan_repository(&root).unwrap();
    assert_eq!(repo.files_with_language(Language::Cpp).count(), 1);
    assert!(repo
        .files_with_language(Language::C)
        .any(|f| f.path == "include/util.h"));

    // Symbols: namespace function, out-of-line method, template, main.
    let main = CppFile::parse(&root.join("src/main.cpp")).unwrap();
    let symbols = main.symbols();
    let names: Vec<_> = symbols.iter().map(|s| s.name.as_str()).collect();
    for expected in ["clamp", "Widget", "compute", "identity", "main"] {
        assert!(names.contains(&expected), "missing {expected}: {names:?}");
    }

    // Dataflow: CFGs lower for every function definition, including
    // out-of-line qualified names (`Widget::compute` → `compute`).
    let graphs = function_graphs_with_variants(&main);
    let graph_names: Vec<_> = graphs.iter().map(|(g, _)| g.name.as_str()).collect();
    for expected in ["clamp", "Widget", "~Widget", "compute", "identity", "main"] {
        assert!(
            graph_names.contains(&expected),
            "missing graph {expected}: {graph_names:?}"
        );
    }

    // Concepts consume the canonical semantic model for C++ files.
    let (classifications, _) = concepts::classify_repository(
        &root,
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert!(classifications
        .iter()
        .any(|c| c.entity.id == "function:src/main.cpp::main"));
}

#[test]
fn cpp_call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    let entry = fixture("cpp-sample/src/main.cpp");
    let graph = calls::build_call_graph(&entry).unwrap();

    // Positive: `identity<int>(...)` records `identity` and resolves to
    // the template definition; `ns::clamp(...)` resolves by qualified
    // name to the namespace-scope definition in the same file.
    let resolved: Vec<_> = graph.resolved().collect();
    assert!(resolved.iter().any(|e| {
        e.caller.ends_with("main.cpp::main")
            && e.callee_text == "identity"
            && e.callee.as_deref().unwrap().ends_with("main.cpp::identity")
    }));
    assert!(resolved.iter().any(|e| {
        e.callee_text == "ns::clamp"
            && e.callee
                .as_deref()
                .unwrap()
                .ends_with("main.cpp::ns::clamp")
    }));

    // Negative: `w.compute(...)` is a receiver call (no type
    // information), and the bare `clamp(...)` inside `Widget::compute`
    // cannot see `ns::clamp` — container visibility keeps it unresolved.
    assert!(graph.unresolved().any(|e| e.callee_text == "w.compute"));
    assert!(graph
        .unresolved()
        .any(|e| e.caller.ends_with("Widget::compute") && e.callee_text == "clamp"));

    // Persistence under the cpp-call-graph producer.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &entry,
        &fixture("cpp-sample"),
        &graph,
        "cpp-call-graph",
        calls::CPP_CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn go_call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    let entry = fixture("go-sample/main.go");
    let graph = calls::build_call_graph(&entry).unwrap();

    // Positive: `transform.TransformRecord` resolves across packages
    // via the go.mod module mapping.
    let resolved: Vec<_> = graph.resolved().collect();
    assert_eq!(resolved.len(), 2);
    assert!(resolved.iter().any(|e| e.caller.ends_with("main.go::main")
        && e.callee_text == "transform.TransformRecord"
        && e.callee
            .as_deref()
            .unwrap()
            .ends_with("transform.go::TransformRecord")));
    // Same-package bare call resolves too.
    assert!(resolved
        .iter()
        .any(|e| e.callee_text == "helper"
            && e.callee.as_deref().unwrap().ends_with("main.go::helper")));

    // Negative: stdlib calls (`fmt.Println`, `strings.*`) stay
    // unresolved rather than being guessed.
    assert!(graph.unresolved().any(|e| e.callee_text == "fmt.Println"));
    assert!(graph
        .unresolved()
        .any(|e| e.callee_text == "strings.TrimSpace"));

    // Persistence under the go-call-graph producer.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &entry,
        &fixture("go-sample"),
        &graph,
        "go-call-graph",
        calls::GO_CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn c_call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    let entry = fixture("c-sample/src/main.c");
    let graph = calls::build_call_graph(&entry).unwrap();

    // Positive: `transform_record` resolves across translation units —
    // declared by transform.h (in main.c's include closure) and defined
    // in the sibling transform.c of the link cluster.
    let resolved: Vec<_> = graph.resolved().collect();
    assert!(resolved.iter().any(|e| {
        e.caller.ends_with("main.c::main")
            && e.callee_text == "transform_record"
            && e.callee
                .as_deref()
                .unwrap()
                .ends_with("transform.c::transform_record")
    }));
    // Same-file static call resolves too.
    assert!(resolved.iter().any(|e| {
        e.callee_text == "helper" && e.callee.as_deref().unwrap().ends_with("main.c::helper")
    }));

    // Negative: `<stdio.h>` is an angle include, so libc calls stay
    // unresolved rather than being guessed.
    assert!(graph.unresolved().any(|e| e.callee_text == "printf"));
    assert!(graph.unresolved().any(|e| e.callee_text == "puts"));

    // Persistence under the c-call-graph producer.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &entry,
        &fixture("c-sample"),
        &graph,
        "c-call-graph",
        calls::C_CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn c_call_graph_applies_compile_command_defines() {
    use strata_cli::calls;

    // A link-cluster project whose compile_commands.json defines the
    // macro gating `gated`: edge variants drop the `LINUX` atom.
    let dir = std::env::temp_dir().join(format!("strata-c-calls-defs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.c"),
        "#ifdef LINUX\nint gated(void) { return plain(); }\n#else\nint gated(void) { return 0; }\n#endif\nint plain(void) { return 1; }\nint caller(void) { return gated() + plain(); }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("compile_commands.json"),
        r#"[{"directory": ".", "file": "lib.c",
             "arguments": ["cc", "-DLINUX", "-c", "lib.c"]}]"#,
    )
    .unwrap();

    let entry = dir.join("lib.c");
    let graph = calls::build_call_graph(&entry).unwrap();
    assert!(!graph.edges.is_empty());
    for e in &graph.edges {
        assert!(
            e.variant.is_agnostic(),
            "edge {} carries {:?} despite -DLINUX",
            e.callee_text,
            e.variant.features
        );
    }

    // Removing the database restores the syntactic atoms.
    std::fs::remove_file(dir.join("compile_commands.json")).unwrap();
    let graph = calls::build_call_graph(&entry).unwrap();
    assert!(graph
        .edges
        .iter()
        .any(|e| e.variant.features.contains("LINUX")));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn js_call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    let entry = fixture("js-sample/main.js");
    let graph = calls::build_call_graph(&entry).unwrap();

    // Positive: named ESM imports, namespace member calls, and
    // same-file calls all resolve across the module tree.
    let resolved: Vec<_> = graph.resolved().collect();
    for (text, suffix) in [
        ("transformRecord", "transform.js::transformRecord"),
        ("formatName", "format.js::formatName"),
        ("util.decorate", "util.js::decorate"),
        ("render", "main.js::render"),
        ("helper", "main.js::helper"),
    ] {
        assert!(
            resolved
                .iter()
                .any(|e| e.callee_text == text && e.callee.as_deref().unwrap().ends_with(suffix)),
            "missing resolved edge {text} -> {suffix}"
        );
    }

    // Negative: `console.log`, `missingCall`, and method calls on
    // unknown receivers stay unresolved.
    assert!(graph.unresolved().any(|e| e.callee_text == "console.log"));
    assert!(graph.unresolved().any(|e| e.callee_text == "missingCall"));
    assert!(graph.unresolved().any(|e| e.callee_text == "s.trim"));

    // Persistence under the js-call-graph producer.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &entry,
        &fixture("js-sample"),
        &graph,
        "js-call-graph",
        calls::JS_CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn js_dataflow_and_concepts_cover_fixture() {
    use strata_frontends::js::cfg::function_graphs;
    use strata_frontends::js::JsFile;

    // CFG extraction + a data-flow analysis on a JS file.
    let file = JsFile::parse(&fixture("js-sample/lib/transform.js")).unwrap();
    let graphs = function_graphs(&file);
    assert!(graphs.iter().any(|g| g.name == "transformRecord"));
    let results =
        reaching_definitions(graphs.iter().find(|g| g.name == "transformRecord").unwrap());
    assert!(!results.is_empty());

    // Concepts classify JS file and function entities, with call
    // evidence flowing from the JsProject call graph.
    let dir = fixture("js-sample");
    let (classifications, _) = concepts::classify_repository(
        &dir,
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert!(classifications
        .iter()
        .any(|c| c.entity.id == "function:main.js::main"));
    let ctx = concepts::load_context(&dir).unwrap();
    let profiles = concepts::build_profiles(&ctx, &concepts::DataflowEvidence::default());
    let render = profiles
        .iter()
        .find(|p| p.entity.id == "function:main.js::render")
        .expect("render profile");
    assert!(render.calls.iter().any(|c| c == "transformRecord"));
    assert!(render.calls.iter().any(|c| c == "decorate"));
}

#[test]
fn ts_call_graph_resolves_fixture_edges() {
    use strata_cli::calls;

    let entry = fixture("ts-sample/main.ts");
    let graph = calls::build_call_graph(&entry).unwrap();

    // Positive: named ESM imports and same-file calls resolve across
    // the .ts module tree (roadmap 2C).
    let resolved: Vec<_> = graph.resolved().collect();
    for (text, suffix) in [
        ("transformRecord", "transform.ts::transformRecord"),
        ("decorate", "util.ts::decorate"),
        ("render", "main.ts::render"),
        ("helper", "main.ts::helper"),
    ] {
        assert!(
            resolved
                .iter()
                .any(|e| e.callee_text == text && e.callee.as_deref().unwrap().ends_with(suffix)),
            "missing resolved edge {text} -> {suffix}"
        );
    }

    // Negative: `console.log` and globals stay unresolved; type-only
    // imports (`type Id`) contribute no bindings.
    assert!(graph.unresolved().any(|e| e.callee_text == "console.log"));
    assert!(graph.unresolved().any(|e| e.callee_text == "String"));

    // Persistence under the ts-call-graph producer.
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    calls::store_call_edges(
        &store,
        &entry,
        &fixture("ts-sample"),
        &graph,
        "ts-call-graph",
        calls::TS_CALL_GRAPH_ASSUMPTIONS,
        &Variant::agnostic(),
        None,
    )
    .unwrap();
    assert_eq!(
        store.query_by_type("call_edge").unwrap().len(),
        graph.edges.len()
    );
}

#[test]
fn ts_concepts_cover_fixture() {
    // TypeScript files classify and carry call evidence through the
    // same ModuleProject path as JavaScript.
    let dir = fixture("ts-sample");
    let (classifications, _) = concepts::classify_repository(
        &dir,
        &strata_core::concepts::builtin_definitions(),
        &concepts::DataflowEvidence::default(),
    )
    .unwrap();
    assert!(classifications
        .iter()
        .any(|c| c.entity.id == "function:main.ts::main"));
    let ctx = concepts::load_context(&dir).unwrap();
    let profiles = concepts::build_profiles(&ctx, &concepts::DataflowEvidence::default());
    let render = profiles
        .iter()
        .find(|p| p.entity.id == "function:main.ts::render")
        .expect("render profile");
    assert!(render.calls.iter().any(|c| c == "transformRecord"));
    assert!(render.calls.iter().any(|c| c == "decorate"));
}

#[test]
fn ts_dataflow_covers_fixture() {
    // TypeScript CFG lowering feeds the shared data-flow analyses
    // (roadmap 2C continuation): reaching definitions over the
    // ts-sample fixture.
    use strata_core::dataflow::{constant_propagation, reaching_definitions, ConstValue};
    use strata_frontends::ts::cfg::function_graphs;
    use strata_frontends::ts::TsFile;

    let file = TsFile::parse(&fixture("ts-sample/main.ts")).unwrap();
    let graphs = function_graphs(&file);
    for name in ["render", "helper", "main"] {
        assert!(graphs.iter().any(|g| g.name == name), "missing {name}");
    }
    let render = graphs.iter().find(|g| g.name == "render").unwrap();
    let results = reaching_definitions(render);
    assert!(!results.is_empty());

    // Constant propagation sees through `as` expressions and type
    // annotations.
    let file = TsFile::parse_str(
        PathBuf::from("t.ts"),
        "function f(c: boolean) {\n\
         \tconst x = 5 as const;\n\
         \tlet y = x as number;\n\
         \tif (c) { y = 5; } else { y = 5; }\n\
         \treturn x + y;\n\
         }\n"
        .to_string(),
    );
    let graphs = function_graphs(&file);
    let g = graphs.iter().find(|g| g.name == "f").unwrap();
    let facts = constant_propagation(g);
    let by_var: std::collections::HashMap<&str, &ConstValue> = facts
        .iter()
        .map(|f| (f.variable.as_str(), &f.value))
        .collect();
    assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
    assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
}

#[test]
fn constant_propagation_reports_literal_and_copy_uses() {
    use std::path::PathBuf;
    use strata_core::dataflow::{constant_propagation, ConstValue};
    use strata_frontends::js::cfg::function_graphs;
    use strata_frontends::js::JsFile;

    let file = JsFile::parse_str(
        PathBuf::from("t.js"),
        "function f(c) {\n\
         \tconst x = 5;\n\
         \tlet y = x;\n\
         \tlet z = x + 1;\n\
         \tif (c) { y = 5; } else { y = 5; }\n\
         \treturn x + y + z;\n\
         }\n"
        .to_string(),
    );
    let graphs = function_graphs(&file);
    let g = graphs.iter().find(|g| g.name == "f").unwrap();
    let facts = constant_propagation(g);
    let by_var: std::collections::HashMap<&str, &ConstValue> = facts
        .iter()
        .map(|f| (f.variable.as_str(), &f.value))
        .collect();
    // x is 5 everywhere; y converges to 5 on both branches; z folds
    // `x + 1` to 6 via expression evaluation.
    assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
    assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
    assert_eq!(by_var.get("z"), Some(&&ConstValue::Int(6)));
}

#[test]
fn available_expressions_reports_recomputations() {
    use strata_core::dataflow::available_expressions;
    use strata_frontends::js::cfg::function_graphs;
    use strata_frontends::js::JsFile;

    let file = JsFile::parse_str(
        PathBuf::from("t.js"),
        "function f(x, y) {\n\
         \tlet a = x + y;\n\
         \tlet b = x + y;\n\
         \tif (x > 0) { let c = x * 2; }\n\
         \treturn a + b;\n\
         }\n"
        .to_string(),
    );
    let graphs = function_graphs(&file);
    let g = graphs.iter().find(|g| g.name == "f").unwrap();
    let blocks = available_expressions(g);
    // `x + y` is computed on every path, so it is available at exit.
    assert!(blocks
        .iter()
        .any(|b| b.available_out.iter().any(|e| e.to_string() == "x + y")));
    // The second `x + y` definition recomputes an available expression.
    assert!(blocks
        .iter()
        .any(|b| b.recomputed.iter().any(|r| r.expr.to_string() == "x + y")));
}

#[test]
fn file_defined_concepts_classify_entities() {
    // `--definitions` loads versioned TOML concept files alongside the
    // built-in catalog (roadmap 2.7 / concepts.md "versioned definition
    // storage").
    let defs = concepts::load_definitions(&[fixture("concept-defs")]).unwrap();
    assert!(defs.iter().any(|d| d.name == "pipeline-entry"));
    // Builtins are still present.
    assert!(defs.iter().any(|d| d.name == "data-transformer"));

    let (classifications, _) =
        concepts::classify_repository(&vs(), &defs, &concepts::DataflowEvidence::default())
            .unwrap();
    let entry = classifications
        .iter()
        .find(|c| c.concept == "pipeline-entry" && c.entity.id == "function:app/src/main.rs::main")
        .expect("pipeline-entry classification for main.rs::main");
    assert_eq!(entry.verdict, Verdict::Match);
    // The definition file path is recorded in provenance assumptions.
    assert!(entry
        .provenance
        .assumptions
        .iter()
        .any(|a| a.contains("entry-point.toml")));

    // A non-entry function satisfies the required predicate but lacks
    // supporting evidence, so it is only a candidate.
    let helper = classifications
        .iter()
        .find(|c| {
            c.concept == "pipeline-entry"
                && c.entity.id == "function:app/src/lib.rs::transform_record"
        })
        .expect("pipeline-entry classification for transform_record");
    assert_eq!(helper.verdict, Verdict::Candidate);
}

#[test]
fn duplicate_concept_names_are_rejected() {
    // A file redefining a built-in concept name is an error, not a
    // silent override.
    let dir = std::env::temp_dir().join(format!("strata-dup-concept-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("dup.toml"),
        "name = \"data-transformer\"\napplies_to=[\"file\"]\nmin_supporting=0\n",
    )
    .unwrap();
    let err = concepts::load_definitions(std::slice::from_ref(&dir)).unwrap_err();
    assert!(err.to_string().contains("data-transformer"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn entities_export_round_trips_and_feeds_plugin() {
    use std::time::Duration;

    // `strata concepts --export` produces the strata-entities/1 payload
    // that plugins consume (roadmap 2.5).
    let doc =
        concepts::export_entities(&vs(), &strata_core::concepts::builtin_definitions()).unwrap();
    assert_eq!(doc["schema"], "strata-entities/1");
    assert!(!doc["profiles"].as_array().unwrap().is_empty());
    assert!(!doc["classifications"].as_array().unwrap().is_empty());

    // Entity types round-trip through serde (profiles deserialize back).
    let profiles: Vec<strata_core::concepts::EntityProfile> =
        serde_json::from_value(doc["profiles"].clone()).unwrap();
    assert!(profiles
        .iter()
        .any(|p| p.entity.id.contains("transform_record")));
    let semantic: strata_core::semantic_model::SemanticFile =
        serde_json::from_value(serde_json::json!({
            "language": "rust",
            "symbols": [],
            "imports": [],
            "calls": [],
            "comments": [],
            "file_doc": "",
            "symbol_docs": []
        }))
        .unwrap();
    assert_eq!(semantic.language, Language::Rust);

    // The example classify-report plugin consumes the payload.
    let plugins = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins");
    let entries = strata_core::plugin::discover_plugins(&plugins).unwrap();
    let entry = entries
        .iter()
        .find(|e| {
            e.manifest
                .as_ref()
                .is_ok_and(|m| m.name == "classify-report")
        })
        .expect("classify-report plugin discovered");
    let manifest = entry.manifest.as_ref().unwrap();
    let resp = strata_core::plugin::run_plugin(
        manifest,
        &entry.dir,
        &strata_core::plugin::request("summarize", &doc),
        Duration::from_secs(10),
    )
    .unwrap();
    assert_eq!(resp["found"], serde_json::json!(true));
    assert!(resp["totals"]["match"].as_u64().unwrap() > 0);

    // navigate drills from entity id to profile + classifications.
    let nav_input = serde_json::json!({
        "profiles": doc["profiles"],
        "classifications": doc["classifications"],
        "entity_id": "function:app/src/lib.rs::transform_record",
    });
    let resp = strata_core::plugin::run_plugin(
        manifest,
        &entry.dir,
        &strata_core::plugin::request("navigate", &nav_input),
        Duration::from_secs(10),
    )
    .unwrap();
    assert_eq!(resp["found"], serde_json::json!(true));
    assert_eq!(
        resp["location"]["file"],
        serde_json::json!("app/src/lib.rs")
    );
}

#[test]
fn package_json_fixture_models_workspace_and_bins() {
    // `strata package` parses the npm build model: metadata, scripts,
    // dependency sections, workspace resolution, and bin entries
    // (roadmap 2.4).
    let root = fixture("package-json-sample");
    let model =
        strata_core::build::package_json::parse_package_json(&root.join("package.json")).unwrap();
    assert_eq!(model.name.as_deref(), Some("strata-fixture-monorepo"));
    assert!(model.private);
    assert_eq!(model.module_type.as_deref(), Some("module"));
    assert_eq!(model.scripts.len(), 3);
    assert_eq!(
        model
            .dependencies_of(strata_core::build::package_json::DepKind::Dev)
            .count(),
        2
    );
    assert_eq!(model.engines.len(), 2);

    // Workspaces resolve to the three member dirs with package.json.
    assert_eq!(model.workspaces, vec!["packages/*".to_string()]);
    assert_eq!(model.workspace_dirs.len(), 3);
    assert!(model
        .workspace_dirs
        .iter()
        .any(|d| d.ends_with("packages/app")));

    // Member manifests parse independently; bin string/object forms
    // and dependency sections are all captured.
    let app =
        strata_core::build::package_json::parse_package_json(&root.join("packages/app")).unwrap();
    assert_eq!(
        app.bin.get("fixture-app").map(String::as_str),
        Some("./bin/app.js")
    );
    assert_eq!(
        app.dependencies_of(strata_core::build::package_json::DepKind::Normal)
            .count(),
        2
    );
    assert!(app.exports.is_none());
    // `imports` `#`-specifier map is modeled.
    let app_imports = app.imports.as_ref().expect("app imports map");
    assert_eq!(app_imports.entries.len(), 2);
    assert!(app_imports.entries.contains_key("#helpers"));
    let lib =
        strata_core::build::package_json::parse_package_json(&root.join("packages/lib")).unwrap();
    let lib_exports = lib.exports.as_ref().expect("lib exports map");
    assert_eq!(lib_exports.entries.len(), 4);
    assert!(lib_exports.entries.contains_key("./feature"));
    assert!(lib_exports
        .entries
        .values()
        .any(|t| matches!(t, strata_core::build::package_json::ExportTarget::Blocked)));
    let tool =
        strata_core::build::package_json::parse_package_json(&root.join("packages/tool")).unwrap();
    // String bin binds the unscoped package name.
    assert_eq!(
        tool.bin.get("fixture-tool").map(String::as_str),
        Some("./cli.js")
    );
    assert_eq!(
        tool.dependencies_of(strata_core::build::package_json::DepKind::Peer)
            .count(),
        1
    );
}

#[test]
fn concept_suites_pass_for_builtin_and_file_defined_concepts() {
    // 2F/F3: per-concept test suites (positive/negative/ambiguous/
    // counterexample cases) run against builtins plus file-defined
    // concepts loaded from the suite dir's concepts/ subdir.
    let reports =
        strata_core::concept_suite::run_builtin_suites(&fixture("concept-suites")).unwrap();
    assert_eq!(reports.len(), 2);
    for r in &reports {
        let failed: Vec<_> = r
            .results
            .as_ref()
            .map(|rs| {
                rs.iter()
                    .filter(|c| !c.passed)
                    .map(|c| c.case.clone())
                    .collect()
            })
            .unwrap_or_default();
        assert!(r.passed(), "suite {} failed cases: {failed:?}", r.concept);
    }
}

#[test]
fn concept_suites_run_via_cli_helper() {
    // `strata concepts suites` runs per-concept test suites (2F/F3)
    // against builtins plus the suite dir's concepts/ subdir.
    let reports = concepts::run_suites(&fixture("concept-suites"), &[]).unwrap();
    assert_eq!(reports.len(), 2);
    assert!(reports.iter().all(|r| r.passed()));

    // A suite expecting the wrong verdict reports failure.
    let dir = std::env::temp_dir().join(format!("strata-suite-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bad.toml"),
        "concept = \"data-transformer\"\n\n[[cases]]\nname = \"wrong\"\nexpect = \"match\"\nentity_name = \"unrelated_fn\"\nsource = \"let x = 1;\"\nsymbol_kinds = [\"function\"]\n",
    )
    .unwrap();
    let reports = concepts::run_suites(&dir, &[]).unwrap();
    assert!(!reports[0].passed());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn compile_commands_fixture_parses_both_entry_forms() {
    // `strata compile-commands` parses a compile_commands.json
    // database (roadmap 2B/B2): `command` and `arguments` entry
    // forms, flag extraction, and directory discovery.
    let root = fixture("compile-commands-sample");

    // Directory discovery finds build/compile_commands.json.
    let found = strata_core::build::compile_commands::find_compile_commands(&root).unwrap();
    assert!(found.ends_with("build/compile_commands.json"));

    let db = strata_core::build::compile_commands::parse_compile_commands(&found).unwrap();
    assert_eq!(db.entries.len(), 2);
    assert_eq!(db.skipped_entries, 1);

    let e0 = &db.entries[0];
    assert_eq!(e0.compiler(), Some("cc"));
    assert_eq!(e0.defines, vec!["FEATURE_A".to_string()]);
    assert_eq!(e0.include_dirs, vec!["../include".to_string()]);
    assert_eq!(e0.std.as_deref(), Some("c11"));
    assert_eq!(e0.file, PathBuf::from("../src/main.c"));
    assert_eq!(
        e0.resolved_output(),
        Some(e0.directory.join("CMakeFiles/app.dir/src/main.c.o"))
    );

    let e1 = &db.entries[1];
    assert_eq!(e1.compiler(), Some("cc"));
    assert_eq!(e1.defines, vec!["FEATURE_B=2".to_string()]);
    assert_eq!(e1.include_dirs, vec!["/opt/sysroot/include".to_string()]);
    assert_eq!(e1.resolved_file().file_name().unwrap(), "util.c");
}

#[test]
fn cmake_presets_fixture_parses_all_sections() {
    // `strata cmake-presets` parses CMakePresets.json (roadmap 2B/B4):
    // configure/build/test/workflow presets with directory discovery.
    let root = fixture("cmake-presets-sample");

    let found = strata_core::build::cmake_presets::find_cmake_presets(&root).unwrap();
    assert_eq!(found.file_name().unwrap(), "CMakePresets.json");

    let p = strata_core::build::cmake_presets::parse_cmake_presets(&found).unwrap();
    assert_eq!(p.version, Some(6));
    assert_eq!(p.configure_presets.len(), 2);
    assert_eq!(p.build_presets.len(), 1);
    assert_eq!(p.test_presets.len(), 1);
    assert_eq!(p.workflow_presets.len(), 1);
    assert_eq!(p.workflow_presets[0].steps.len(), 3);
    assert_eq!(p.skipped_entries, 1);
}

#[test]
fn tsconfig_fixture_merges_extends_chain() {
    // `strata tsconfig` parses tsconfig/jsconfig with extends
    // resolution (roadmap 2C remaining): JSONC comments/trailing
    // commas, relative extends, child-wins compilerOptions merge,
    // and list-field inheritance.
    let app = fixture("tsconfig-sample/packages/app");
    let found = strata_core::build::tsconfig::find_tsconfig(&app).unwrap();
    assert_eq!(found.file_name().unwrap(), "tsconfig.json");

    let cfg = strata_core::build::tsconfig::parse_tsconfig(&found).unwrap();
    let o = &cfg.compiler_options;
    // Child target wins over the base's ES2020.
    assert_eq!(o.target.as_deref(), Some("ES2022"));
    // Base options inherited: module/moduleResolution/strict/lib/types.
    assert_eq!(o.module.as_deref(), Some("NodeNext"));
    assert_eq!(o.module_resolution.as_deref(), Some("NodeNext"));
    assert_eq!(o.strict, Some(true));
    assert_eq!(o.lib, vec!["es2020", "dom"]);
    assert_eq!(o.types, vec!["node"]);
    // Child-only options.
    assert_eq!(o.jsx.as_deref(), Some("react-jsx"));
    assert_eq!(o.composite, Some(true));
    assert_eq!(o.paths.get("@app/*"), Some(&vec!["src/*".to_string()]));
    // List fields: include from child, exclude inherited from base.
    assert_eq!(cfg.include, vec!["src/**/*"]);
    assert_eq!(cfg.exclude, vec!["node_modules", "dist"]);
    assert_eq!(cfg.references.len(), 1);
    assert_eq!(cfg.references[0].path, "../lib");
    // Extends provenance: one resolved relative entry; base recorded.
    assert_eq!(cfg.extends.len(), 1);
    assert!(cfg.extends[0].resolved.is_some());
    assert_eq!(cfg.base_files.len(), 1);
    assert!(cfg.base_files[0].ends_with("tsconfig.base.json"));
    // AUDIT-BUILD-002: per-field provenance — inherited `exclude`
    // originates from the base config, child-set `include`/
    // `references` from the leaf (paths resolve against the
    // originating file's directory per tsc semantics).
    let canon = |p: &std::path::Path| p.canonicalize().unwrap();
    assert_eq!(
        canon(&cfg.field_sources["exclude"]),
        canon(&cfg.base_files[0])
    );
    assert!(canon(&cfg.field_sources["include"]).ends_with("tsconfig.json"));
    assert!(canon(&cfg.field_sources["references"]).ends_with("tsconfig.json"));
    assert!(cfg.field_sources.contains_key("compilerOptions.target"));

    // jsconfig.json parses identically (lib fallback has no target).
    let lib = fixture("tsconfig-sample/packages/lib");
    let found = strata_core::build::tsconfig::find_tsconfig(&lib).unwrap();
    assert_eq!(found.file_name().unwrap(), "jsconfig.json");
    let cfg = strata_core::build::tsconfig::parse_tsconfig(&found).unwrap();
    assert_eq!(cfg.compiler_options.check_js, Some(true));
    assert_eq!(cfg.compiler_options.lib, vec!["dom", "es2021"]);
    assert!(cfg.compiler_options.target.is_none());
}

#[test]
fn tsconfig_fixture_feeds_version_detection() {
    // `strata versions` reports the effective ECMAScript target as a
    // `javascript` language declaration (extends-merged).
    let root = fixture("tsconfig-sample");
    let versions = strata_core::versions::detect_versions(&root).unwrap();
    let js: Vec<&str> = versions
        .iter()
        .filter(|v| v.name == "javascript")
        .map(|v| v.version.as_str())
        .collect();
    // app/tsconfig.json -> ES2022 -> "2022"; lib/jsconfig.json has no
    // target -> highest lib es* entry "es2021" -> "2021". Sorted by
    // (name, source): packages/app precedes packages/lib.
    assert_eq!(js, ["2022", "2021"]);
}

#[test]
fn entities_command_extracts_semantic_facts() {
    // 2E/E2: `strata entities` lowers each parseable file to the
    // canonical semantic model and stores semantic_entity/symbol/
    // import facts with canonical entity ids.
    let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
    let summary = strata_cli::entities::extract_entities(
        &vs(),
        Some(&store),
        &Variant::agnostic(),
        None,
        None,
    )
    .unwrap();
    assert!(
        summary.files >= 4,
        "expected parsed files, got {}",
        summary.files
    );
    assert_eq!(summary.entities, summary.files);

    let entities = store.query_by_type("semantic_entity").unwrap();
    assert_eq!(entities.len(), summary.files);
    for fact in &entities {
        let Fact::SemanticEntity { entity_id, .. } = fact else {
            panic!("expected semantic_entity fact");
        };
        assert!(entity_id.starts_with("file:"), "{entity_id}");
    }

    let symbols = store.query_by_type("symbol").unwrap();
    assert!(symbols.len() >= summary.symbols);
    for fact in &symbols {
        let Fact::Symbol { id, .. } = fact else {
            panic!("expected symbol fact");
        };
        // Canonical entity ids carry a kind prefix.
        assert!(
            id.starts_with("function:")
                || id.starts_with("class:")
                || id.starts_with("module:")
                || id.contains(":"),
            "{id}"
        );
    }
}

#[test]
fn entities_command_applies_compile_command_variants() {
    // 2E follow-up: C/C++ entity facts carry preprocessor variants, and
    // compile_commands.json -D/-U defines resolve #ifdef atoms for the
    // file's translation unit (docs/decisions/compile-command-variants.md).
    let dir = std::env::temp_dir().join(format!(
        "strata-entities-cc-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("gated.c"),
        "#ifdef LINUX\nint gated(void) { return 0; }\n#endif\n#ifdef OTHER\n#include \"other.h\"\n#endif\nint plain(void) { return 1; }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("compile_commands.json"),
        r#"[{"directory": ".", "file": "gated.c",
             "arguments": ["cc", "-DLINUX", "-c", "gated.c"]}]"#,
    )
    .unwrap();

    let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
    strata_cli::entities::extract_entities(&dir, Some(&store), &Variant::agnostic(), None, None)
        .unwrap();

    let agnostic = Variant::agnostic();
    let linux = agnostic.clone().with_feature("LINUX");
    let other = agnostic.clone().with_feature("OTHER");

    // `-DLINUX` resolves the gated function's #ifdef: it is stored
    // agnostically rather than under a LINUX feature constraint.
    let agnostic_symbols = store
        .query_by_type_for_variant("symbol", &agnostic)
        .unwrap();
    assert!(agnostic_symbols.iter().any(|f| matches!(
        f,
        Fact::Symbol { name, file_path, .. } if name == "gated" && file_path == "gated.c"
    )));
    assert!(!store
        .query_by_type_for_variant("symbol", &linux)
        .unwrap()
        .iter()
        .any(|f| matches!(f, Fact::Symbol { name, .. } if name == "gated")));

    // `OTHER` is not defined, so the gated include keeps its feature.
    assert!(store
        .query_by_type_for_variant("import", &other)
        .unwrap()
        .iter()
        .any(|f| matches!(f, Fact::Import { module, .. } if module == "other.h")));
    assert!(!store
        .query_by_type_for_variant("import", &agnostic)
        .unwrap()
        .iter()
        .any(|f| matches!(f, Fact::Import { module, .. } if module == "other.h")));

    // Defining OTHER on rerun makes the same import agnostic.
    std::fs::write(
        dir.join("compile_commands.json"),
        r#"[{"directory": ".", "file": "gated.c",
             "arguments": ["cc", "-DLINUX", "-DOTHER", "-c", "gated.c"]}]"#,
    )
    .unwrap();
    strata_cli::entities::extract_entities(&dir, Some(&store), &Variant::agnostic(), None, None)
        .unwrap();
    assert!(store
        .query_by_type_for_variant("import", &agnostic)
        .unwrap()
        .iter()
        .any(|f| matches!(f, Fact::Import { module, .. } if module == "other.h")));
    assert!(store
        .query_by_type_for_variant("import", &other)
        .unwrap()
        .is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn entities_command_applies_go_and_rust_variants() {
    // 2E follow-up: Go entity facts carry the file's //go:build
    // variant and Rust entity facts carry #[cfg]/#![cfg] variants,
    // conjoined with the invocation --variant
    // (docs/decisions/compile-command-variants.md).
    let dir = std::env::temp_dir().join(format!(
        "strata-entities-go-rust-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("gated.go"),
        "//go:build linux\n\npackage main\n\nfunc Gated() int { return 1 }\nfunc Plain() int { return 2 }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("cfg.rs"),
        "#![cfg(feature = \"alloc\")]\n\n#[cfg(feature = \"serde\")]\nuse std::fmt::Debug;\n\n#[cfg(feature = \"serde\")]\nfn gated() {}\n\nfn plain() {}\n",
    )
    .unwrap();

    let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
    strata_cli::entities::extract_entities(&dir, Some(&store), &Variant::agnostic(), None, None)
        .unwrap();

    let agnostic = Variant::agnostic();
    let linux = Variant::platform("linux");
    let alloc = agnostic.clone().with_feature("alloc");
    let alloc_serde = alloc.clone().with_feature("serde");

    // Go: every fact in the file is tagged with the build variant.
    for fact_type in ["semantic_entity", "symbol"] {
        let tagged = store.query_by_type_for_variant(fact_type, &linux).unwrap();
        assert!(
            tagged.iter().any(|f| match f {
                Fact::SemanticEntity { entity_id, .. } => entity_id == "file:gated.go",
                Fact::Symbol { file_path, .. } => file_path == "gated.go",
                _ => false,
            }),
            "expected gated.go {fact_type} under linux variant"
        );
        assert!(
            store
                .query_by_type_for_variant(fact_type, &agnostic)
                .unwrap()
                .iter()
                .all(|f| match f {
                    Fact::SemanticEntity { entity_id, .. } => entity_id != "file:gated.go",
                    Fact::Symbol { file_path, .. } => file_path != "gated.go",
                    _ => true,
                }),
            "gated.go {fact_type} leaked into the agnostic variant"
        );
    }

    // Rust: the file anchor and ungated items carry only the inner
    // #![cfg]; #[cfg]-gated items and imports conjoin their own gates.
    let alloc_entities = store
        .query_by_type_for_variant("semantic_entity", &alloc)
        .unwrap();
    assert!(alloc_entities.iter().any(|f| matches!(
        f,
        Fact::SemanticEntity { entity_id, .. } if entity_id == "file:cfg.rs"
    )));

    let alloc_symbols = store.query_by_type_for_variant("symbol", &alloc).unwrap();
    assert!(alloc_symbols.iter().any(|f| matches!(
        f,
        Fact::Symbol { name, file_path, .. } if name == "plain" && file_path == "cfg.rs"
    )));
    assert!(!alloc_symbols.iter().any(|f| matches!(
        f,
        Fact::Symbol { name, .. } if name == "gated"
    )));

    let alloc_serde_symbols = store
        .query_by_type_for_variant("symbol", &alloc_serde)
        .unwrap();
    assert!(alloc_serde_symbols.iter().any(|f| matches!(
        f,
        Fact::Symbol { name, file_path, .. } if name == "gated" && file_path == "cfg.rs"
    )));

    // The cfg-gated `use` import carries the same conjoined variant.
    let alloc_serde_imports = store
        .query_by_type_for_variant("import", &alloc_serde)
        .unwrap();
    assert!(alloc_serde_imports.iter().any(|f| matches!(
        f,
        Fact::Import { module, file_path, .. } if module == "std::fmt" && file_path == "cfg.rs"
    )));
    assert!(store
        .query_by_type_for_variant("import", &alloc)
        .unwrap()
        .iter()
        .all(|f| !matches!(f, Fact::Import { module, .. } if module == "std::fmt")));

    // A conflicting invocation variant drops the file's facts: a
    // linux-only Go file holds under no windows configuration.
    let windows = Variant::platform("windows");
    strata_cli::entities::extract_entities(&dir, Some(&store), &windows, None, None).unwrap();
    assert!(store.query_by_type("semantic_entity").unwrap().iter().all(
        |f| !matches!(f, Fact::SemanticEntity { entity_id, .. } if entity_id == "file:gated.go")
    ));
    // The Rust file's variant has no platform constraint, so its facts
    // merge with the windows invocation variant and remain stored.
    let windows_alloc = windows.clone().with_feature("alloc");
    assert!(store
        .query_by_type_for_variant("symbol", &windows_alloc)
        .unwrap()
        .iter()
        .any(|f| matches!(f, Fact::Symbol { name, file_path, .. } if name == "plain" && file_path == "cfg.rs")));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn summaries_propagate_constants_through_calls() {
    use strata_core::summaries::SummaryVal;

    // Roadmap 2D/D4: a small crate where `add1` is called with a
    // literal through one hop; its parameter and return summaries
    // must reflect the propagated constant.
    let dir = std::env::temp_dir().join(format!("strata-summaries-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn add1(x: i64) -> i64 { x + 1 }\n\
         fn caller() -> i64 { add1(41) }\n",
    )
    .unwrap();

    let reports = strata_cli::summaries::compute(&dir.join("src/lib.rs")).unwrap();
    let add1 = reports
        .iter()
        .find(|(entity, _)| entity.ends_with("::add1"))
        .map(|(_, s)| s)
        .expect("add1 summary");
    assert_eq!(
        add1.params,
        vec![SummaryVal::Const(strata_core::dataflow::ConstValue::Int(
            41
        ))]
    );
    // `x + 1` with x = 41 evaluates to 42.
    assert_eq!(
        add1.returns,
        SummaryVal::Const(strata_core::dataflow::ConstValue::Int(42))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_error_returns_failure_for_text_and_json_modes() {
    use strata_core::error::ErrorClass;
    assert_eq!(
        strata_cli::cli_error(false, "usage", ErrorClass::Usage, "boom"),
        std::process::ExitCode::FAILURE
    );
    assert_eq!(
        strata_cli::cli_error(true, "not_found", ErrorClass::NotFound, "boom"),
        std::process::ExitCode::FAILURE
    );
}

#[test]
fn analyze_stores_repository_facts() {
    let dir = std::env::temp_dir().join(format!("strata-analyze-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "/// Adds two numbers.\npub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nrust-version = \"1.70\"\n",
    )
    .unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let summary = strata_cli::analyze::run(
        &dir,
        &store,
        &strata_cli::analyze::AnalyzeOptions {
            variant: Some(&strata_core::variant::Variant::agnostic()),
            extra_definitions: &[],
            config: None,
            with_callgraph: false,
            with_dataflow: false,
            dataflow_db: None,
            cache_dir: None,
            profile: None,
        },
    )
    .unwrap();
    assert_eq!(summary.files, 1);
    assert_eq!(summary.symbols, 1);
    assert!(summary.classifications > 0);
    assert!(summary.language_capabilities > 0);

    let types: std::collections::BTreeSet<String> = store
        .query_exported(&Default::default())
        .unwrap()
        .into_iter()
        .map(|f| f.fact_type)
        .collect();
    assert!(types.contains("symbol"));
    assert!(types.contains("semantic_entity"));
    assert!(types.contains("concept_classification"));
    assert!(types.contains("language_capability"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_collects_diagnostic_facts_as_payload() {
    use strata_cli::diagnostics;
    use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
    use strata_core::fact_store::{Fact, FactQuery, FactStore, Provenance};
    use strata_core::variant::Variant;

    let dir = std::env::temp_dir().join(format!("strata-diag-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("facts.db");
    let store = FactStore::open(&db).unwrap();

    let provenance = Provenance {
        source: "src/lib.rs".to_string(),
        producer: "entities.parse".to_string(),
        ..Default::default()
    };
    store
        .insert_with_variant(
            &Fact::Diagnostic {
                diagnostic: Diagnostic::new(
                    DiagnosticKind::ParseError,
                    Severity::Error,
                    "unexpected token",
                    "src/lib.rs",
                    3,
                    4,
                    "test",
                ),
                provenance,
            },
            &Variant::agnostic(),
        )
        .unwrap();
    // A non-diagnostic fact must not leak into the payload.
    store
        .insert_with_variant(
            &Fact::File {
                path: "src/lib.rs".to_string(),
                language: "rust".to_string(),
                provenance: Provenance::default(),
            },
            &Variant::agnostic(),
        )
        .unwrap();

    let query = FactQuery {
        fact_type: Some("diagnostic".to_string()),
        ..Default::default()
    };
    let report = diagnostics::collect(&store, &query).unwrap();
    assert_eq!(report.matched, 1);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].kind, DiagnosticKind::ParseError);
    assert_eq!(report.files, 1);
    assert_eq!(report.malformed, 0);

    let payload = diagnostics::payload(&report);
    assert_eq!(payload["schema"], "strata-diagnostics/1");
    assert_eq!(payload["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(payload["coverage"]["files_with_diagnostics"], 1);

    // --kind filter narrows to the matching diagnostic kind.
    let mut kind_query = query.clone();
    kind_query.diag_kind = Some("missing_token".to_string());
    assert_eq!(
        diagnostics::collect(&store, &kind_query).unwrap().matched,
        0
    );
    kind_query.diag_kind = Some("parse_error".to_string());
    assert_eq!(
        diagnostics::collect(&store, &kind_query).unwrap().matched,
        1
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_suppress_rules_partition_by_rule_id() {
    use strata_cli::diagnostics;
    use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
    use strata_core::fact_store::{Fact, FactQuery, FactStore, Provenance};
    use strata_core::variant::Variant;

    let dir = std::env::temp_dir().join(format!("strata-diag-sup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // `finding = "diagnostic"` + `rule_id` suppresses only the
    // matching-rule diagnostic; `kind` narrows independently.
    std::fs::write(
        dir.join("strata.toml"),
        "[[suppress]]\nfinding = \"diagnostic\"\nrule_id = \"F401\"\n",
    )
    .unwrap();
    let db = dir.join("facts.db");
    let store = FactStore::open(&db).unwrap();
    let diag = |rule_id: &str| Fact::Diagnostic {
        diagnostic: Diagnostic::new(
            DiagnosticKind::AnalysisFinding,
            Severity::Warning,
            "unused import",
            "src/lib.rs",
            1,
            0,
            "ruff",
        )
        .with_rule_id(rule_id),
        provenance: Provenance {
            source: "src/lib.rs".to_string(),
            producer: "ingest.ruff".to_string(),
            ..Default::default()
        },
    };
    store
        .insert_with_variant(&diag("F401"), &Variant::agnostic())
        .unwrap();
    store
        .insert_with_variant(&diag("F841"), &Variant::agnostic())
        .unwrap();
    drop(store);

    let query = FactQuery {
        fact_type: Some("diagnostic".to_string()),
        ..Default::default()
    };
    let mut report = diagnostics::collect(&FactStore::open(&db).unwrap(), &query).unwrap();
    assert_eq!(report.diagnostics.len(), 2);
    diagnostics::apply_suppressions(&mut report, &db.to_string_lossy());
    assert_eq!(report.suppressed, 1);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].rule_id.as_deref(), Some("F841"));
    assert_eq!(report.files, 1);
    assert_eq!(
        diagnostics::payload(&report)["coverage"]["suppressed"],
        serde_json::json!(1)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_suppression_paginates_active_rows() {
    use strata_cli::diagnostics;
    use strata_core::diagnostics::{Diagnostic, DiagnosticKind, Severity};
    use strata_core::fact_store::{Fact, FactQuery, FactStore, Provenance};
    use strata_core::variant::Variant;

    let dir = std::env::temp_dir().join(format!("strata-diag-page-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Suppressed rows must not consume `--limit` slots: with limit=2
    // the first page returns the two *active* diagnostics and counts
    // both suppressed rows; the cursor resumes after the last
    // consumed row so nothing is skipped or double-counted.
    std::fs::write(
        dir.join("strata.toml"),
        "[[suppress]]\nfinding = \"diagnostic\"\nrule_id = \"F401\"\n",
    )
    .unwrap();
    let db = dir.join("facts.db");
    let store = FactStore::open(&db).unwrap();
    let diag = |rule_id: &str, file: &str| Fact::Diagnostic {
        diagnostic: Diagnostic::new(
            DiagnosticKind::AnalysisFinding,
            Severity::Warning,
            "d",
            file,
            1,
            0,
            "ruff",
        )
        .with_rule_id(rule_id),
        provenance: Provenance {
            source: file.to_string(),
            producer: "ingest.ruff".to_string(),
            ..Default::default()
        },
    };
    // Insert order: suppressed, active, suppressed, active, active.
    for f in [
        diag("F401", "src/a.rs"),
        diag("F841", "src/b.rs"),
        diag("F401", "src/c.rs"),
        diag("F841", "src/d.rs"),
        diag("F841", "src/e.rs"),
    ] {
        store.insert_with_variant(&f, &Variant::agnostic()).unwrap();
    }
    drop(store);
    let store = FactStore::open(&db).unwrap();

    let mut query = FactQuery {
        fact_type: Some("diagnostic".to_string()),
        limit: Some(2),
        ..Default::default()
    };
    let page1 = diagnostics::collect_filtered(&store, &query, &db.to_string_lossy()).unwrap();
    let names: Vec<&str> = page1.diagnostics.iter().map(|d| d.file.as_str()).collect();
    assert_eq!(names, vec!["src/b.rs", "src/d.rs"]);
    assert_eq!(page1.suppressed, 2);
    assert_eq!(page1.matched, 4);
    let cursor = page1.cursor.expect("page 1 should have a cursor");

    query.after_id = Some(cursor);
    let page2 = diagnostics::collect_filtered(&store, &query, &db.to_string_lossy()).unwrap();
    let names: Vec<&str> = page2.diagnostics.iter().map(|d| d.file.as_str()).collect();
    assert_eq!(names, vec!["src/e.rs"]);
    assert_eq!(page2.suppressed, 0);
    assert_eq!(page2.cursor, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_with_callgraph_stores_call_edges() {
    let dir = std::env::temp_dir().join(format!("strata-analyze-cg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn a() { b(); }\nfn b() {}\nfn c() { b(); }\n",
    )
    .unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let summary = strata_cli::analyze::run(
        &dir,
        &store,
        &strata_cli::analyze::AnalyzeOptions {
            variant: Some(&variant),
            extra_definitions: &[],
            config: None,
            with_callgraph: true,
            with_dataflow: false,
            dataflow_db: None,
            cache_dir: None,
            profile: None,
        },
    )
    .unwrap();
    assert_eq!(summary.call_graphs, 1);
    assert_eq!(summary.call_edges, 2);

    let edges = store
        .query_exported(&strata_core::fact_store::FactQuery {
            fact_type: Some("call_edge".to_string()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(edges.len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_profile_editor_limits_dataflow_analyses() {
    // 2D/D5: `--profile editor` narrows the `--with-dataflow`
    // analysis set to the fast intraprocedural subset and records the
    // profile in fact provenance.
    let dir = std::env::temp_dir().join(format!("strata-analyze-prof-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 1 }\n").unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let summary = strata_cli::analyze::run(
        &dir,
        &store,
        &strata_cli::analyze::AnalyzeOptions {
            variant: Some(&variant),
            extra_definitions: &[],
            config: None,
            with_callgraph: false,
            with_dataflow: true,
            dataflow_db: Some(db.to_str().unwrap()),
            cache_dir: None,
            profile: Some(strata_core::profiles::AnalysisProfile::Editor),
        },
    )
    .unwrap();
    assert_eq!(summary.analysis_profile, Some("editor"));
    // The editor set is five analyses over one file.
    assert_eq!(summary.dataflow_runs, 5);
    assert_eq!(summary.dataflow_failures, 0);

    let facts = store.query_exported(&Default::default()).unwrap();
    assert!(facts
        .iter()
        .any(|f| f.provenance.configuration.as_deref() == Some("analysis-profile=editor")));
    // `interprocedural-summaries` is not in the editor set.
    assert!(!facts.iter().any(|f| f.fact_type == "function_summary"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_dataflow_function_ids_are_repo_relative() {
    // 2D/D2: `function_summary` entities relativize against the
    // canonicalized analyze root so they join with the repo-relative
    // ids `entities`/`call_edge` facts carry — not the absolute
    // `file.absolute_path` the dataflow pipeline lowers.
    let dir = std::env::temp_dir().join(format!("strata-analyze-fid-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn f(x: i32) -> i32 { x + 1 }\nfn g() -> i32 { f(1) }\n",
    )
    .unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    strata_cli::analyze::run(
        &dir,
        &store,
        &strata_cli::analyze::AnalyzeOptions {
            variant: Some(&variant),
            extra_definitions: &[],
            config: None,
            with_callgraph: false,
            with_dataflow: true,
            dataflow_db: Some(db.to_str().unwrap()),
            cache_dir: None,
            profile: None,
        },
    )
    .unwrap();

    let facts = store.query_exported(&Default::default()).unwrap();
    let entities: Vec<String> = facts
        .iter()
        .filter(|f| f.fact_type == "function_summary")
        .map(|f| {
            let v: serde_json::Value = serde_json::from_str(&f.data).unwrap();
            v["entity"].as_str().unwrap_or_default().to_string()
        })
        .collect();
    assert!(!entities.is_empty(), "expected function_summary facts");
    for entity in &entities {
        assert!(
            entity.starts_with("function:src/lib.rs::"),
            "entity id not repo-relative: {entity}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_dataflow_digest_skip_rerun() {
    // Roadmap 4.1 B8: a second `analyze --with-dataflow` over an
    // unchanged tree skips every file whose input digest matches —
    // zero runs, all skipped — and a content change invalidates only
    // that file's digest.
    let dir = std::env::temp_dir().join(format!("strata-analyze-digest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 1 }\n").unwrap();
    std::fs::write(dir.join("src/other.rs"), "fn g() -> i32 { 2 }\n").unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let run = || {
        strata_cli::analyze::run(
            &dir,
            &store,
            &strata_cli::analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &[],
                config: None,
                with_callgraph: false,
                with_dataflow: true,
                dataflow_db: Some(db.to_str().unwrap()),
                cache_dir: None,
                profile: None,
            },
        )
        .unwrap()
    };

    let first = run();
    assert_eq!(first.dataflow_failures, 0);
    assert_eq!(first.dataflow_skipped, 0);
    assert!(first.dataflow_runs > 0);
    let runs_per_file = first.dataflow_runs / 2;

    // Unchanged rerun: every file×analysis skipped, nothing recomputed.
    let second = run();
    assert_eq!(second.dataflow_runs, 0);
    assert_eq!(second.dataflow_failures, 0);
    assert_eq!(second.dataflow_skipped, first.dataflow_runs);

    // Touch one file: only its analyses rerun (2 files → half the
    // previous run count recomputes, the rest skip).
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 2 }\n").unwrap();
    let third = run();
    assert_eq!(third.dataflow_failures, 0);
    assert_eq!(third.dataflow_runs, runs_per_file);
    assert_eq!(third.dataflow_skipped, first.dataflow_runs - runs_per_file);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_entities_digest_skip_rerun() {
    // Roadmap 4.1 digest-skip extension: a second `analyze` over an
    // unchanged tree skips every file whose entity input digest
    // matches — no recompute, facts kept — and a content change
    // invalidates only that file's digest.
    let dir = std::env::temp_dir().join(format!("strata-analyze-entdigest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 1 }\n").unwrap();
    std::fs::write(dir.join("src/other.rs"), "fn g() -> i32 { 2 }\n").unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let run = || {
        strata_cli::analyze::run(
            &dir,
            &store,
            &strata_cli::analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &[],
                config: None,
                with_callgraph: false,
                with_dataflow: false,
                dataflow_db: None,
                cache_dir: None,
                profile: None,
            },
        )
        .unwrap()
    };

    let first = run();
    assert_eq!(first.entities_skipped, 0);
    assert!(first.files > 0);

    // Unchanged rerun: every previously-lowered file skipped.
    let second = run();
    assert_eq!(second.entities_skipped, first.files);
    assert_eq!(second.files, 0);
    assert_eq!(second.entities, 0);

    // Touch one file: only it recomputes; the rest stay skipped.
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 2 }\n").unwrap();
    let third = run();
    assert_eq!(third.files, 1);
    assert_eq!(third.entities_skipped, first.files - 1);

    // The fact store still holds both files' entity facts (skipped
    // files kept theirs; the touched file was replaced).
    let symbols = store.query_by_type("symbol").unwrap().len();
    assert!(symbols >= 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_concepts_digest_skip_rerun() {
    // Roadmap 4.1 digest-skip extension: a second `analyze` over an
    // unchanged tree skips the whole concepts pass — the stored
    // whole-pass input digest matches — and a content change
    // invalidates it. The fact store itself is excluded from the
    // digest's file set (a pass output, not an input).
    let dir =
        std::env::temp_dir().join(format!("strata-analyze-concdigest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 1 }\n").unwrap();
    std::fs::write(dir.join("src/other.rs"), "fn g() -> i32 { 2 }\n").unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let run = || {
        strata_cli::analyze::run(
            &dir,
            &store,
            &strata_cli::analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &[],
                config: None,
                with_callgraph: false,
                with_dataflow: false,
                dataflow_db: Some(db.to_str().unwrap()),
                cache_dir: None,
                profile: None,
            },
        )
        .unwrap()
    };

    let first = run();
    assert_eq!(first.concepts_skipped, 0);
    assert!(first.classifications > 0);

    // Unchanged rerun: the whole concepts pass skipped.
    let second = run();
    assert_eq!(second.concepts_skipped, 1);
    assert_eq!(second.classifications, 0);

    // Touch one file: the pass recomputes.
    std::fs::write(dir.join("src/lib.rs"), "fn f(x: i32) -> i32 { x + 2 }\n").unwrap();
    let third = run();
    assert_eq!(third.concepts_skipped, 0);
    assert_eq!(third.classifications, first.classifications);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_callgraph_digest_skip_rerun() {
    // Roadmap 4.1 digest-skip extension: a second `analyze
    // --with-callgraph` over an unchanged tree skips every seed —
    // the stored whole-pass input digest matches — keeping the
    // `call_edge` facts untouched, and a content change invalidates
    // the digest.
    let dir = std::env::temp_dir().join(format!("strata-analyze-cgdigest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn two() -> i32 { 2 }\nfn caller() -> i32 { two() + 1 }\n",
    )
    .unwrap();

    let db = dir.join("facts.db");
    let store = strata_core::fact_store::FactStore::open(&db).unwrap();
    let variant = strata_core::variant::Variant::agnostic();
    let run = || {
        strata_cli::analyze::run(
            &dir,
            &store,
            &strata_cli::analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &[],
                config: None,
                with_callgraph: true,
                with_dataflow: false,
                dataflow_db: Some(db.to_str().unwrap()),
                cache_dir: None,
                profile: None,
            },
        )
        .unwrap()
    };

    let first = run();
    assert_eq!(first.callgraph_skipped, 0);
    assert!(first.call_graphs > 0);
    assert!(first.call_edges > 0);

    // Unchanged rerun: every seed skipped; stored edges kept.
    let second = run();
    assert_eq!(second.call_graphs, 0);
    assert_eq!(second.call_edges, 0);
    assert_eq!(second.callgraph_skipped, first.call_graphs);
    assert!(!store.query_by_type("call_edge").unwrap().is_empty());

    // Touch the crate: the pass recomputes.
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn two() -> i32 { 3 }\nfn caller() -> i32 { two() + 1 }\n",
    )
    .unwrap();
    let third = run();
    assert_eq!(third.callgraph_skipped, 0);
    assert_eq!(third.call_graphs, first.call_graphs);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_deep_profile_seeds_interprocedural_constants() {
    // 2D/D4 consumer: under the `deep` profile, `constant-propagation`
    // seeds call results from context-insensitive summaries, so `x`
    // in `let x = two()` is a proven constant; the `cli` profile
    // stays intraprocedural.
    let dir = std::env::temp_dir().join(format!("strata-analyze-iprop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn two() -> i32 { 2 }\nfn caller() -> i32 { let x = two(); x + 1 }\n",
    )
    .unwrap();

    let run = |profile: strata_core::profiles::AnalysisProfile| {
        let db = dir.join(format!("facts-{}.db", profile.name()));
        let store = strata_core::fact_store::FactStore::open(&db).unwrap();
        let variant = strata_core::variant::Variant::agnostic();
        strata_cli::analyze::run(
            &dir,
            &store,
            &strata_cli::analyze::AnalyzeOptions {
                variant: Some(&variant),
                extra_definitions: &[],
                config: None,
                with_callgraph: false,
                with_dataflow: true,
                dataflow_db: Some(db.to_str().unwrap()),
                cache_dir: None,
                profile: Some(profile),
            },
        )
        .unwrap();
        store.query_exported(&Default::default()).unwrap()
    };

    let deep_facts = run(strata_core::profiles::AnalysisProfile::Deep);
    let seeded = deep_facts.iter().any(|f| {
        f.fact_type == "constant_propagation"
            && f.provenance
                .assumptions
                .iter()
                .any(|a| a.contains("interprocedural mode"))
    });
    assert!(seeded, "expected interprocedural constant_propagation fact");

    let cli_facts = run(strata_core::profiles::AnalysisProfile::Cli);
    assert!(!cli_facts.iter().any(|f| {
        f.fact_type == "constant_propagation"
            && f.provenance
                .assumptions
                .iter()
                .any(|a| a.contains("interprocedural mode"))
    }));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_model_canonical_lowering_covers_fixtures() {
    // 2B/B1: every build parser lowers into the canonical
    // `core::build::project::BuildProject` consumed by
    // `strata build-model`.
    use strata_core::build::project::{
        self, BuildProjectKind, CanonicalTargetKind, EdgeKind, PackageSource,
    };

    // Makefile (vertical-slice): targets, depends_on edges, commands.
    let make = project::lower_makefile(&build::parse_makefile(&vs().join("Makefile")).unwrap());
    assert_eq!(make.kind, BuildProjectKind::Make);
    assert!(make
        .targets
        .iter()
        .any(|t| t.name == "transform" && t.kind == CanonicalTargetKind::Phony));
    assert!(make.edges.iter().any(|e| e.kind == EdgeKind::DependsOn));
    assert!(!make.commands.is_empty());

    // Cargo: targets + declared packages + cfg/features variant sources.
    let cargo_root = fixture("cargo-sample");
    let cargo = project::lower_cargo(
        &strata_core::build::cargo::parse_cargo_toml(&cargo_root.join("Cargo.toml")).unwrap(),
    );
    assert_eq!(cargo.kind, BuildProjectKind::CargoPackage);
    assert!(cargo
        .targets
        .iter()
        .any(|t| t.kind == CanonicalTargetKind::Lib));
    assert!(cargo
        .packages
        .iter()
        .any(|p| p.source == PackageSource::Registry));

    // CMake: executable/library/custom targets + custom-command.
    let cmake_root = fixture("cmake-sample");
    let cmake = project::lower_cmake(
        &strata_core::build::cmake::parse_cmake(&cmake_root.join("CMakeLists.txt")).unwrap(),
    );
    assert_eq!(cmake.kind, BuildProjectKind::CMake);
    assert!(cmake
        .targets
        .iter()
        .any(|t| t.kind == CanonicalTargetKind::Bin));

    // Meson: targets + dependency() packages + options variant sources.
    let meson_root = fixture("meson-sample");
    let meson = project::lower_meson(
        &strata_core::build::meson::parse_meson(&meson_root.join("meson.build")).unwrap(),
    );
    assert_eq!(meson.kind, BuildProjectKind::Meson);
    assert!(meson
        .targets
        .iter()
        .any(|t| t.kind == CanonicalTargetKind::Bin));
    assert!(!meson.variants.is_empty());

    // package.json: workspace members + scripts/commands + deps.
    let npm_root = fixture("package-json-sample");
    let npm = project::lower_package_json(
        &strata_core::build::package_json::parse_package_json(&npm_root.join("package.json"))
            .unwrap(),
    );
    assert_eq!(npm.kind, BuildProjectKind::Npm);
    assert_eq!(npm.members.len(), 3);
    assert!(npm
        .packages
        .iter()
        .any(|p| p.source == PackageSource::Registry));

    // compile_commands.json: entries become compile BuildCommands.
    let cc = project::lower_compile_commands(
        &strata_core::build::compile_commands::parse_compile_commands(&fixture(
            "compile-commands-sample/build/compile_commands.json",
        ))
        .unwrap(),
    );
    assert_eq!(cc.kind, BuildProjectKind::CompileDb);
    assert_eq!(cc.commands.len(), 2);

    // CMakePresets: configure/build/test presets become commands.
    let presets = project::lower_cmake_presets(
        &strata_core::build::cmake_presets::parse_cmake_presets(&fixture(
            "cmake-presets-sample/CMakePresets.json",
        ))
        .unwrap(),
    );
    assert_eq!(presets.kind, BuildProjectKind::CMakePresets);
    assert_eq!(presets.commands.len(), 4);

    // Merge composes fragments deterministically.
    let target_count = make.targets.len();
    let mut merged = make.clone();
    merged.merge(make);
    assert_eq!(merged.targets.len(), target_count);
}

#[test]
fn concept_profiles_consume_canonical_build_targets() {
    // 2B acceptance: stage evidence is not Makefile-only — a Cargo
    // manifest lowers into canonical targets whose `sources` give
    // repo files stage evidence with no Makefile present.
    let root = fixture("cargo-sample");
    let ctx = concepts::load_context(&root).unwrap();
    assert!(!ctx.canonical.is_empty());
    let profiles = concepts::build_profiles(&ctx, &concepts::DataflowEvidence::default());
    let stages_of = |id: &str| {
        profiles
            .iter()
            .find(|p| p.entity.id == id)
            .unwrap_or_else(|| panic!("missing profile {id}"))
            .stages
            .clone()
    };
    assert!(stages_of("file:src/lib.rs").contains(&"cargo_sample".to_string()));
    assert!(stages_of("file:src/bin/tool.rs").contains(&"tool".to_string()));
    assert!(stages_of("file:examples/demo.rs").contains(&"demo".to_string()));

    // The vertical slice still gets Makefile evidence: recipe-text
    // mentions and canonical target sources union into the same
    // stage names as before.
    let vs_ctx = concepts::load_context(&vs()).unwrap();
    let vs_profiles = concepts::build_profiles(&vs_ctx, &concepts::DataflowEvidence::default());
    let report = vs_profiles
        .iter()
        .find(|p| p.entity.id == "file:scripts/report.py")
        .expect("report.py profile");
    assert!(report.stages.contains(&"report".to_string()));
}

#[test]
fn compile_commands_targets_feed_stage_evidence() {
    // compile_commands.json entries lower to Artifact targets whose
    // `sources` give C files stage evidence (2B/B2 consumer).
    let dir = std::env::temp_dir().join(format!("strata-cc-stages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.c"), "int main(void) { return 0; }\n").unwrap();
    std::fs::write(
        dir.join("compile_commands.json"),
        r#"[{"directory": ".", "file": "src/main.c",
             "arguments": ["cc", "-c", "src/main.c"]}]"#,
    )
    .unwrap();

    let ctx = concepts::load_context(&dir).unwrap();
    let profiles = concepts::build_profiles(&ctx, &concepts::DataflowEvidence::default());
    let main = profiles
        .iter()
        .find(|p| p.entity.id == "file:src/main.c")
        .expect("main.c profile");
    assert!(main.stages.contains(&"main".to_string()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn analyze_stores_build_diagnostics_facts() {
    // 2B/B5: `strata analyze` persists BuildProject diagnostics as
    // `diagnostic` facts under the `build-model` producer. The
    // compile-commands fixture has one skipped entry → one diagnostic.
    let root = fixture("compile-commands-sample");
    let store = FactStore::open(Path::new(":memory:")).unwrap();
    let summary = analyze::run(&root, &store, &analyze::AnalyzeOptions::default()).unwrap();
    assert_eq!(summary.build_diagnostics, 1);
    let facts = store.query_by_type("diagnostic").unwrap();
    assert!(facts.iter().any(|f| matches!(
        f,
        Fact::Diagnostic { diagnostic, .. }
            if diagnostic.producer == "build-project"
                && diagnostic.message.contains("skipped")
    )));

    // Rerun replaces rather than accumulates.
    let summary = analyze::run(&root, &store, &analyze::AnalyzeOptions::default()).unwrap();
    assert_eq!(summary.build_diagnostics, 1);
    assert_eq!(store.query_by_type("diagnostic").unwrap().len(), 1);
}
