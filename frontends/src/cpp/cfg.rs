//! Control-flow graph extraction for C++ function bodies.
//!
//! Shares the C CFG builder ([`crate::c::cfg`]) — the C++-only
//! constructs it lowers (`for_range_loop`, `try_statement`/
//! `catch_clause`, `throw_statement`, `co_return_statement`,
//! `condition_clause` conditions, and `structured_binding_declarator`s)
//! are inert for C inputs. This module supplies C++ name resolution
//! (`qualified_identifier`, `operator_name`, `destructor_name`) and
//! the assumption list.
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - `try`/`catch` approximates exception edges: every try-body
//!   block reaches each catch entry (any statement may throw and
//!   catch types are unmatched), catch parameters bind definitions,
//!   and `throw` kills the fallthrough path; uncaught propagation to
//!   the caller is not modeled
//! - `for (x : range)` evaluates the iterable once, binds the loop
//!   variable once per iteration, and treats the has-next condition
//!   as unknown (both loop-body and exit edges are taken)
//! - `if (init; cond)` lowers the init statement before the
//!   condition; a condition declaration (`if (T x = e)`) binds the
//!   declared names and takes both condition edges (the
//!   contextual-bool test is unmodeled)
//! - Lambda bodies lower to their own `<lambda@LINE:COL>` graphs;
//!   free variables and capture-specifier reads (`[x]`, `[z = f()]`)
//!   are uses of the enclosing function. Parameter default arguments
//!   and `mutable`/trailing-return-type qualifiers are unmodeled
//! - `co_await`/`co_yield` are flat expressions; `co_return` exits
//!   like `return`
//! - Variable identity is by name only (see `core::dataflow`)

use strata_core::dataflow::{prune_unreachable_edges, FunctionGraph};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{declarator_name_node, function_declarator_for, join_container, scope_prefix, CppFile};
use crate::c::cfg::{build_function_inner, build_lambda_graph};
use crate::c::node_text;

/// Assumptions under which C++ CFGs (and therefore data-flow results)
/// are produced. Attach these to fact-store provenance.
pub const CPP_CFG_ASSUMPTIONS: &[&str] = &[
    "nested function and class-member definitions are separate scopes and are not part of the enclosing function",
    "type expressions are not modeled as uses",
    "&&, ||, !, and ?: get short-circuit edges in condition position and at the top level of value positions (both outcomes converge on a join); nested inside other expressions they are evaluated straight-line",
    "top-level comma expressions in value position emit one statement per operand; commas nested inside other expressions are flattened",
    "switch case values are evaluated in the head block; statements before the first case run in the head",
    "goto and plain labels are modeled; dead fallthrough lowers into unreachable orphan blocks reported by `unreachable-blocks`, and labels in dead code revive the path only when goto-targeted",
    "preprocessor conditionals inside bodies are descended into unconditionally",
    "assignments nested inside expressions bind definitions; ordering within one expression is flattened except top-level comma operands and short-circuit operands",
    "variable identity is by name only",
    "try/catch approximates exception edges: every try-body block reaches each catch entry (any statement may throw; catch types are unmatched — recorded as error_edges for error-path analysis), catch parameters bind definitions, and throw kills the fallthrough path; uncaught propagation to the caller is not modeled",
    "for-range loops evaluate the iterable once, bind the loop variable once per iteration, and treat the has-next condition as unknown (both edges taken)",
    "structured bindings (auto [a, b] = ...) bind every pattern identifier",
    "lambda bodies lower to separate <lambda@LINE:COL> graphs; free variables and capture-specifier reads are uses of the enclosing function; parameter default arguments are unmodeled",
    "if/while/for/switch init statements (if (init; cond)) lower before the condition; condition declarations (if (T x = e)) bind the declared names and take both condition edges",
    "co_await/co_yield are flat expressions; co_return exits the function like return",
];

/// Extract a CFG for every function definition in the file, in
/// source order. The graph `name` is the bare declared name.
pub fn function_graphs(file: &CppFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by
/// the preprocessor conditionals enclosing each function (see
/// [`CppFile::variant_for`]). Functions outside any conditional get
/// the agnostic variant.
pub fn function_graphs_with_variants(file: &CppFile) -> Vec<(FunctionGraph, Variant)> {
    graphs_with_variant_fn(file, |node| file.variant_for(&node))
}

/// [`function_graphs_with_variants`] evaluated against compile-command
/// defines (see [`crate::c::preproc::variant_for_source_with_defines`]).
pub fn function_graphs_with_defines(
    file: &CppFile,
    defines: &std::collections::BTreeSet<String>,
) -> Vec<(FunctionGraph, Variant)> {
    graphs_with_variant_fn(file, |node| file.variant_for_with_defines(&node, defines))
}

fn graphs_with_variant_fn(
    file: &CppFile,
    variant_for: impl Fn(Node) -> Variant,
) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = Vec::new();
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_definition" => {
                graphs.push((build_function(&file.source, node), variant_for(node)));
            }
            // Lambdas lower to their own `<lambda@LINE:COL>` graphs;
            // their free variables and capture-specifier reads are
            // recorded as uses of the enclosing function by the
            // shared builder's expression collectors.
            "lambda_expression" => {
                graphs.push((build_lambda_graph(&file.source, node), variant_for(node)));
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    graphs.reverse();
    for (graph, _) in graphs.iter_mut() {
        prune_unreachable_edges(graph);
        graph.assign_function_id(file.path());
    }
    graphs
}

/// Lower one `function_definition` node: resolve the declared name
/// (bare leaf name, e.g. `compute` for `Widget::compute`) and its
/// `function_declarator` for parameters, then hand off to the shared
/// C builder.
fn build_function(source: &str, func: Node) -> FunctionGraph {
    let declarator = func.child_by_field_name("declarator");
    let named = declarator.and_then(|d| declarator_name_node(&d, source));
    let name = named
        .as_ref()
        .map(|(n, _)| node_text(n, source).to_string())
        .unwrap_or_else(|| "<anonymous>".to_string());
    // Entity-ish qualifier for interprocedural summaries (2D/D4):
    // ancestor namespace/class scopes joined with the declarator's
    // own `qualified_identifier` scope (`W::compute`, `ns::W::m`).
    let qualified_scope = named
        .as_ref()
        .map(|(_, scope)| scope.clone())
        .unwrap_or_default();
    let qualifier = join_container(&scope_prefix(&func, source), &qualified_scope)
        .map(|c| format!("{c}::{name}"));
    // A nameless declarator has no call-graph entity.
    let deferred = named.is_none();
    let func_declarator = named.and_then(|(n, _)| function_declarator_for(&n));
    let mut graph = build_function_inner(source, func, name, func_declarator, false, qualifier);
    graph.deferred = deferred;
    graph
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{
        dead_stores, liveness, reaching_definitions, unreachable_blocks, CallRecord, ConstValue,
        Expr, ReturnValue,
    };

    fn parse_str(src: &str) -> CppFile {
        CppFile::parse_str(PathBuf::from("t.cpp"), src.to_string())
    }

    fn graph_for<'a>(graphs: &'a [FunctionGraph], name: &str) -> &'a FunctionGraph {
        graphs
            .iter()
            .find(|g| g.name == name)
            .unwrap_or_else(|| panic!("no function named {name}"))
    }

    fn all_uses(g: &FunctionGraph) -> Vec<&str> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect()
    }

    fn all_defs(g: &FunctionGraph) -> Vec<&str> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter().map(|d| d.variable.as_str()))
            .collect()
    }

    #[test]
    fn extracts_graphs_for_cpp_constructs() {
        let src = "\
namespace n { int f(int x) { return x + 1; } }
struct W { W(int v); ~W(); int compute(double x) const; int value; };
W::W(int v) : value(v) {}
W::~W() {}
int W::compute(double x) const { return n::f(value); }
template <typename T> T id(T v) { return v; }
int main() { W w(1); return w.compute(0.5) + id<int>(2); }
";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let names: Vec<&str> = graphs.iter().map(|g| g.name.as_str()).collect();
        for expected in ["f", "W", "~W", "compute", "id", "main"] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
        for g in &graphs {
            for b in &g.blocks {
                for &s in &b.successors {
                    assert!(s < g.blocks.len());
                }
            }
        }
    }

    #[test]
    fn ctor_mem_initializer_uses_count() {
        // `: value(v)` runs before the body: `v` is a use even though
        // the body is empty; the member name is a field_identifier
        // and does not count.
        let f = parse_str("struct W { W(int v); int value; };\nW::W(int v) : value(v) {}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "W");
        let defs = all_defs(g);
        assert!(defs.contains(&"v"), "param def missing: {defs:?}");
        let uses = all_uses(g);
        assert!(uses.contains(&"v"), "init-list use missing: {uses:?}");
        assert!(!uses.contains(&"value"), "member name counted: {uses:?}");
    }

    #[test]
    fn range_for_binds_loop_variable() {
        let f = parse_str(
            "int sum(std::vector<int>& v) {\n\tint total = 0;\n\tfor (int x : v) { total += x; }\n\treturn total;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "sum");
        let defs = all_defs(g);
        for v in ["v", "total", "x"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"v"), "iterable use missing: {uses:?}");
        assert!(uses.contains(&"x"), "loop var use missing: {uses:?}");
        // `x +=` reads x before writing it.
        let g2 = graph_for(&graphs, "sum");
        let rd = reaching_definitions(g2);
        assert!(!rd.is_empty());
        let _ = liveness(g2);
        let _ = dead_stores(g2);
    }

    #[test]
    fn range_for_structured_binding() {
        let f = parse_str(
            "int f(std::vector<std::pair<int,int>>& v) {\n\tint s = 0;\n\tfor (auto [a, b] : v) { s += a + b; }\n\treturn s;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "b"] {
            assert!(defs.contains(&v), "missing binding {v}: {defs:?}");
        }
    }

    #[test]
    fn try_catch_throw_lowered() {
        let f = parse_str(
            "int f() {\n\ttry { g(); } catch (const std::exception& e) { h(e); }\n\tthrow std::runtime_error(\"x\");\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        for v in ["g", "h", "e"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
        // The catch parameter binds a definition.
        let defs = all_defs(g);
        assert!(defs.contains(&"e"), "catch param def missing: {defs:?}");
        // Exception approximation: the try-body block holding `g()`
        // reaches both the normal continuation and the catch entry.
        let try_block = g
            .blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .any(|s| s.uses.iter().any(|u| u.variable == "g"))
            })
            .expect("try body block");
        assert!(
            try_block.successors.len() >= 2,
            "try body block should reach catch + continuation: {:?}",
            try_block.successors
        );
    }

    #[test]
    fn throw_kills_fallthrough_path() {
        let f = parse_str("int f() {\n\tg();\n\tthrow x;\n\tint y = 1;\n\treturn y;\n}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        assert!(uses.contains(&"g") && uses.contains(&"x"), "uses: {uses:?}");
        // Statements after `throw` are dead: `y` is modeled only inside
        // an unreachable orphan block reported by `unreachable-blocks`.
        let unreachable = unreachable_blocks(g);
        assert!(
            unreachable
                .iter()
                .any(|u| u.variables.iter().any(|v| v == "y")),
            "dead code should surface `y`: {unreachable:?}"
        );
    }

    #[test]
    fn if_init_statement_lowered() {
        let f = parse_str("int f() {\n\tif (int x = g(); x > 0) { h(x); }\n\treturn 0;\n}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"x"), "init def missing: {defs:?}");
        let uses = all_uses(g);
        for v in ["g", "x", "h"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
    }

    #[test]
    fn condition_declaration_binds_name() {
        // `while (T x = e)` is a condition declaration: `it` binds and
        // both loop edges are taken (the truthiness test is unmodeled).
        let f = parse_str("int f() {\n\twhile (auto it = next()) { use(it); }\n\treturn 0;\n}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"it"), "condition decl def missing: {defs:?}");
        let uses = all_uses(g);
        for v in ["next", "it", "use"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
    }

    #[test]
    fn structured_binding_declaration() {
        let f = parse_str("int f() {\n\tauto p = g();\n\tauto [a, b] = p;\n\treturn a + b;\n}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["p", "a", "b"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"p"), "init use missing: {uses:?}");
    }

    #[test]
    fn condition_clause_unwrapped() {
        // C++ `if`/`while` conditions are `condition_clause` nodes;
        // `&&` inside must still split into short-circuit blocks.
        let f = parse_str(
            "int f(int a, int b) {\n\tif (a > 0 && b > 0) { return 1; }\n\treturn 0;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // Short-circuit `&&` produces more blocks than a flat branch.
        assert!(g.blocks.len() >= 4, "blocks: {}", g.blocks.len());
        let uses = all_uses(g);
        assert!(uses.contains(&"a") && uses.contains(&"b"), "uses: {uses:?}");
    }

    #[test]
    fn lambda_body_uses_count_flat() {
        let f = parse_str(
            "int f() {\n\tint x = 1;\n\tauto g = [&](int q) { return q + x; };\n\treturn g(2);\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        // `x` is a free variable of the lambda: a capture use of the
        // enclosing function. `q` is a lambda parameter — not an
        // enclosing use.
        assert!(uses.contains(&"x"), "uses: {uses:?}");
        assert!(!uses.contains(&"q"), "param leaked to enclosing: {uses:?}");

        // The lambda lowers to its own `<lambda@LINE:COL>` graph with
        // `q` bound as a parameter definition.
        let lambda = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        let defs = all_defs(lambda);
        assert!(defs.contains(&"q"), "lambda param def missing: {defs:?}");
        let lambda_uses = all_uses(lambda);
        for v in ["q", "x"] {
            assert!(
                lambda_uses.contains(&v),
                "missing lambda use {v}: {lambda_uses:?}"
            );
        }
    }

    #[test]
    fn lambda_capture_specifier_reads_count() {
        // `[z = f()]` evaluates `f()` in the enclosing scope; the
        // bound name `z` is local to the lambda.
        let f = parse_str(
            "int f() {\n\tint x = 1;\n\tauto g = [z = h()](int q) { return q + z + x; };\n\treturn g(2);\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        for v in ["h", "x"] {
            assert!(uses.contains(&v), "missing enclosing use {v}: {uses:?}");
        }
        assert!(!uses.contains(&"z"), "init-capture name leaked: {uses:?}");
        let lambda = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        let lambda_defs = all_defs(lambda);
        assert!(
            lambda_defs.contains(&"z"),
            "init-capture def missing: {lambda_defs:?}"
        );
        // `h()` evaluates at lambda-creation time in the enclosing
        // scope — it is not a use inside the lambda's own graph.
        let lambda_uses = all_uses(lambda);
        assert!(
            !lambda_uses.contains(&"h"),
            "creation-time use leaked: {lambda_uses:?}"
        );
    }

    #[test]
    fn preprocessor_variants_on_graphs() {
        let f = parse_str(
            "#ifdef FEATURE\nint gated(int x) { return x; }\n#endif\nint open() { return 0; }\n",
        );
        let graphs = function_graphs_with_variants(&f);
        let gated = graphs.iter().find(|(g, _)| g.name == "gated").unwrap();
        assert!(gated.1.features.contains("FEATURE"));
        let open = graphs.iter().find(|(g, _)| g.name == "open").unwrap();
        assert!(open.1.is_agnostic());
    }
    fn all_returns(g: &FunctionGraph) -> Vec<&ReturnValue> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.returns.iter())
            .collect()
    }

    fn all_calls(g: &FunctionGraph) -> Vec<&CallRecord> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.calls.iter())
            .collect()
    }

    #[test]
    fn params_qualifier_and_calls_recorded() {
        let f = parse_str(
            "namespace ns { int add(int a, int b) { return a + b; } }\n\
             struct W { int compute(double x) const; int value; };\n\
             int W::compute(double x) const { return ns::add(value, 1); }\n\
             int main() { W w; return w.compute(2); }\n",
        );
        let graphs = function_graphs(&f);

        let add = graph_for(&graphs, "add");
        assert_eq!(add.params, vec!["a", "b"]);
        assert_eq!(add.qualifier.as_deref(), Some("ns::add"));

        let compute = graph_for(&graphs, "compute");
        assert_eq!(compute.params, vec!["x"]);
        assert_eq!(compute.qualifier.as_deref(), Some("W::compute"));
        let calls = all_calls(compute);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].callee, "ns::add");
        assert!(!calls[0].method);

        // `w.compute(0.5)` records a receiver call; `compute` has no
        // receiver parameter, so args align to `x` directly.
        let main = graph_for(&graphs, "main");
        let calls = all_calls(main);
        assert_eq!(calls.len(), 1);
        assert!(calls[0].method);
        assert_eq!(calls[0].callee, "w.compute");
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Const(ConstValue::Int(2)))
        ));

        let rets = all_returns(compute);
        assert_eq!(rets.len(), 1);
        assert!(!rets[0].unit);
    }

    #[test]
    fn in_class_method_gets_container_qualifier() {
        let f = parse_str("struct W {\n\tint m(int a) { return a; }\n};\n");
        let graphs = function_graphs(&f);
        let m = graph_for(&graphs, "m");
        assert_eq!(m.qualifier.as_deref(), Some("W::m"));
        assert_eq!(m.params, vec!["a"]);
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("struct W {\n\tint m(int a) { return a; }\n};\nint f() { return 0; }\n");
        let graphs = function_graphs(&f);
        assert_eq!(
            graph_for(&graphs, "f").function_id.as_deref(),
            Some("function:t.cpp::f")
        );
        assert_eq!(
            graph_for(&graphs, "m").function_id.as_deref(),
            Some("function:t.cpp::W::m")
        );
    }

    /// C++ `try`/`catch` region → handler edges are recorded as
    /// `error_edges` (capability X9 producers; shared `c::cfg`
    /// lowering).
    #[test]
    fn try_catch_records_error_edges() {
        let f = parse_str(
            "int f() {\n    try {\n        g();\n    } catch (...) {\n        h();\n    }\n    return 0;\n}",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert!(!g.error_edges.is_empty());
        let handler = g
            .blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .any(|s| s.uses.iter().any(|u| u.variable == "h"))
            })
            .expect("handler block");
        assert!(g.error_edges.iter().all(|e| e.to == handler.id));
    }
}
