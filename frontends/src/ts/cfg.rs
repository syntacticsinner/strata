//! Control-flow graph extraction for TypeScript/TSX function bodies.
//!
//! The TypeScript grammar extends the JavaScript grammar, so the
//! lowering is shared: [`crate::js::cfg::graphs_for`] walks the tree
//! for the same function-like node kinds (`function`/`function*`
//! declarations and expressions, arrows, `method_definition`s) and
//! lowers bodies with the JavaScript `CfgBuilder`, which additionally
//! understands TypeScript-only node kinds:
//!
//! - `required_parameter`/`optional_parameter` (`x: T`, `x?: T`,
//!   `x: T = v`, destructured patterns) bind definitions and evaluate
//!   default values; `type_annotation`s contribute no uses
//! - `x!`, `x as T`, `x satisfies T`, `<T>x`, and `f<T>`
//!   (instantiation) unwrap to their value expression
//! - `interface`/`type`/`enum`/`namespace`/`declare` statements bind
//!   only their name; `abstract class` lowers like `class`
//! - `public_field_definition` (class fields) is skipped like JS
//!   `field_definition`
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! Everything in [`crate::js::cfg::JS_CFG_ASSUMPTIONS`] applies, plus:
//!
//! - Type positions (annotations, `as`/`satisfies`/assertion types,
//!   `implements` clauses, type arguments/parameters) are erased and
//!   contribute no uses
//! - `enum` member initializers and `namespace`/`module` bodies are
//!   not lowered into the enclosing function (the declared name binds
//!   only); functions inside namespaces still lower to their own
//!   graphs via the file-wide walk
//! - Decorators on parameters/classes are not modeled
//! - Type-aware resolution (which `T` a name refers to) is out of
//!   scope — variable identity remains by name only

use strata_core::dataflow::FunctionGraph;
use strata_core::variant::Variant;

use super::TsFile;
use crate::js::cfg::graphs_for;

/// Assumptions under which TypeScript CFGs (and therefore data-flow
/// results) are produced. Attach these to fact-store provenance.
pub const TS_CFG_ASSUMPTIONS: &[&str] = &[
    "nested function-likes are analyzed as separate graphs; their free variables are recorded as capture uses of the enclosing function, and closures' value flow back to the enclosing scope is not modeled",
    "class field initializers contribute value uses (bindings are not modeled) and static blocks are not modeled; extends heritage is a use",
    "try/catch is approximated: the catch body is reachable from the try body's exit, not every throwing statement",
    "switch case values are evaluated in the head block; every case body is reachable and clauses fall through in source order",
    "logical operators and ternaries are not short-circuit modeled; all operand uses are straight-line",
    "await/yield suspension points and generator semantics are not modeled",
    "var hoisting and TDZ are not modeled; variable identity is by name only",
    "type positions (annotations, as/satisfies/assertion types, implements clauses, type arguments) are erased and contribute no uses",
    "enum member initializers and namespace/module bodies are not lowered; the declared name binds only",
    "decorators are not modeled; type-aware name resolution is out of scope",
];

/// Extract a CFG for every function-like node in the file, in source
/// order. The graph `name` is the declared or inferred binding name.
pub fn function_graphs(file: &TsFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by the
/// file. TypeScript has no build-constraint syntax, so every graph is
/// agnostic; the pairing keeps the CLI uniform with constrained
/// languages.
pub fn function_graphs_with_variants(file: &TsFile) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = graphs_for(file.tree.root_node(), &file.source);
    for (graph, _) in graphs.iter_mut() {
        graph.assign_function_id(file.path());
    }
    graphs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{constant_propagation, reaching_definitions, ConstValue};

    fn parse_str(src: &str) -> TsFile {
        TsFile::parse_str(PathBuf::from("t.ts"), src.to_string())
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
    fn typed_params_and_return_types_become_defs() {
        let f = parse_str(
            "function f(a: number, b: string = g(), ...rest: any[]): number {\n\
             \treturn a;\n\
             }\n\
             const h = (x: number): number => x;\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "b", "rest"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        // `g()` default value is a use; the `: number`/`: string`
        // annotations contribute nothing.
        let uses = all_uses(g);
        assert!(uses.contains(&"g"), "missing use g: {uses:?}");
        assert!(!uses.contains(&"number"));
        assert!(!uses.contains(&"string"));
        assert!(!uses.contains(&"any"));
        let h = graph_for(&graphs, "h");
        assert!(all_defs(h).contains(&"x"));
    }

    #[test]
    fn expression_wrappers_contribute_value_uses_only() {
        let f = parse_str(
            "function f(x: any, y: any) {\n\
             \tlet a = x as number;\n\
             \tlet b = y satisfies object;\n\
             \tlet c = x!;\n\
             \tlet d = g<string>(x);\n\
             \treturn a + b + c + d;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        // Value-side identifiers are uses; type-side names are not.
        for v in ["x", "y", "g"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
        for t in ["number", "object", "string"] {
            assert!(!uses.contains(&t), "type leaked as use {t}: {uses:?}");
        }
        let defs = all_defs(g);
        for v in ["a", "b", "c", "d"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
    }

    #[test]
    fn type_declarations_bind_names_without_type_uses() {
        let f = parse_str(
            "interface I { m(x: number): string }\n\
             type Alias = I;\n\
             enum Color { Red = compute() }\n\
             namespace Ns { export const v = 1; }\n\
             function f(p: I): Alias {\n\
             \tlet c: Color = Color.Red;\n\
             \treturn p;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        assert!(!uses.contains(&"compute"));
        assert!(uses.contains(&"Color"));
        assert!(!uses.contains(&"I"));
        assert!(!uses.contains(&"Alias"));
        assert!(!uses.contains(&"Ns"));
        // The type/enum/namespace names bind as defs in f's scope? No —
        // they are top-level declarations, outside f's body.
        let defs = all_defs(g);
        assert!(defs.contains(&"p"));
        assert!(defs.contains(&"c"));
        assert!(!defs.contains(&"I"));
    }

    #[test]
    fn for_loop_init_with_type_annotation_defs() {
        let f = parse_str(
            "function f(xs: number[]) {\n\
             \tlet sum = 0;\n\
             \tfor (let i: number = 0; i < xs.length; i++) {\n\
             \t\tsum += xs[i]!;\n\
             \t}\n\
             \treturn sum;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["sum", "i", "xs"] {
            assert!(defs.contains(&v), "missing def {v}: {defs:?}");
        }
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn constant_propagation_sees_through_as_expressions() {
        let f = parse_str(
            "function f(c: boolean) {\n\
             \tconst x = 5 as const;\n\
             \tlet y = x as number;\n\
             \treturn y;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let facts = constant_propagation(g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
    }

    #[test]
    fn class_field_arrow_binds_field_name() {
        let f = parse_str(
            "class K {\n\
             \thandler = (e: Event) => { log(e); };\n\
             \trun() { this.handler(null as any); }\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        assert!(graphs.iter().any(|g| g.name == "handler"));
        assert!(graphs.iter().any(|g| g.name == "run"));
        let h = graph_for(&graphs, "handler");
        assert!(all_defs(h).contains(&"e"));
        assert!(all_uses(h).contains(&"log"));
    }

    #[test]
    fn tsx_parses_with_tsx_grammar() {
        let f = TsFile::parse_str(
            PathBuf::from("t.tsx"),
            "function f(x: number) { return <div>{x}</div>; }\n".to_string(),
        );
        assert!(!f.has_error());
        let graphs = function_graphs(&f);
        assert!(graphs.iter().any(|g| g.name == "f"));
    }
    #[test]
    fn summary_evidence_on_typed_graphs() {
        let f = parse_str(
            "namespace ns {\n\
             \texport function add(a: number, b?: number): number { return a + (b ?? 0); }\n\
             }\n\
             class K {\n\
             \tmethod(x: number): number { return x * 2; }\n\
             }\n",
        );
        let graphs = function_graphs(&f);

        let add = graph_for(&graphs, "add");
        assert_eq!(add.params, vec!["a", "b"]);
        assert_eq!(add.qualifier.as_deref(), Some("ns::add"));

        let m = graph_for(&graphs, "method");
        assert_eq!(m.qualifier.as_deref(), Some("K::method"));
        assert_eq!(m.params, vec!["x"]);
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("function f(x: number): number { return x; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.function_id.as_deref(), Some("function:t.ts::f"));
    }
}
