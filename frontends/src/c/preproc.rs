//! Preprocessor-conditional variant derivation for C files.
//!
//! `#if`/`#ifdef`/`#ifndef`/`#elif`/`#else` regions gate whether a
//! declaration participates in a build for a given configuration.
//! This module walks a node's ancestor chain — tree-sitter-c nests
//! conditional regions as `preproc_if`/`preproc_ifdef`/
//! `preproc_ifndef` nodes whose `alternative:` field chains to
//! `preproc_elif`/`preproc_else` — and lowers the enclosing conditions
//! to the [`Variant`] fact dimension so `strata dataflow` tags C facts
//! the way Rust `#[cfg]` and Go build constraints do.
//!
//! # Constraint encoding
//!
//! Every constraint lands in [`Variant::features`]; `platform` stays
//! unconstrained (C has no platform vocabulary here):
//!
//! - `defined(X)`, `#ifdef X`, and bare identifiers in `#if`
//!   expressions lower to the bare macro name `X` (matching the
//!   bare-flag convention used for Rust cfg atoms and Go tags).
//! - `#ifndef X` and `#else`/`#elif`-alternative branches lower to
//!   `c:if:not(X)`-style opaque atoms via [`Cond::canonical`]; `#else`
//!   under `#ifndef X` simplifies back to `X`.
//! - `&&` conjoins (flattened into the feature set); `||`, `!` around
//!   compound expressions, and expressions outside the supported
//!   subset lower to opaque `c:if:any(...)`, `c:if:not(...)`, and
//!   `c:if:unparsed(...)` atoms — conservative: facts only match a
//!   configuration asserting the same atom.
//! - Integer literal `0` is `c:if:false` (never holds); nonzero
//!   literals impose no constraint.
//!
//! # Approximations
//!
//! - Bare identifiers in `#if` expressions are treated like
//!   `defined(X)`; the preprocessor actually substitutes the macro's
//!   value, so `#if X` with `X` defined as `0` is mis-modeled.
//! - Macro calls (`FOO(x)`), comparisons, arithmetic, and other
//!   expression forms are unparsed opaque atoms.
//! - `#include_next` and filename-implied constraints are not
//!   modeled; conditionals inside function bodies remain unconditional
//!   for CFG lowering (see `c::cfg` assumptions).

use std::collections::BTreeSet;

use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{node_text, CFile};
use crate::depth::DepthGuard;

/// Feature atom marking a condition that can never be satisfied
/// (e.g. `#if 0`).
const FALSE_ATOM: &str = "c:if:false";

/// A parsed preprocessor condition.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Cond {
    /// `defined(X)`, `#ifdef X`, or a bare identifier: requires macro
    /// `X`. Lowered to the bare name.
    Atom(String),
    /// `a && b && ...`
    And(Vec<Cond>),
    /// `a || b || ...`
    Or(Vec<Cond>),
    /// `!a`
    Not(Box<Cond>),
    /// Always holds (nonzero literal).
    True,
    /// Never holds (literal `0`).
    False,
    /// Outside the supported expression subset.
    Unparsed(String),
}

impl Cond {
    /// Canonical text for this condition, used inside opaque `c:if:`
    /// atoms. Deterministic for equal conditions.
    fn canonical(&self) -> String {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return String::new();
        }
        match self {
            Cond::Atom(name) => name.clone(),
            Cond::And(parts) => format!("all({})", join_canonical(parts)),
            Cond::Or(parts) => format!("any({})", join_canonical(parts)),
            Cond::Not(inner) => format!("not({})", inner.canonical()),
            Cond::True => "1".to_string(),
            Cond::False => "0".to_string(),
            Cond::Unparsed(text) => text.clone(),
        }
    }

    /// Logical negation with trivial simplifications.
    fn negated(self) -> Cond {
        match self {
            Cond::True => Cond::False,
            Cond::False => Cond::True,
            Cond::Not(inner) => *inner,
            other => Cond::Not(Box::new(other)),
        }
    }
}

fn join_canonical(parts: &[Cond]) -> String {
    parts
        .iter()
        .map(Cond::canonical)
        .collect::<Vec<_>>()
        .join(",")
}

/// Lower a [`Cond`] to the set of `Variant::features` atoms it
/// requires. `Cond::True` yields an empty set.
fn atoms(cond: &Cond) -> BTreeSet<String> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return BTreeSet::new();
    }
    match cond {
        Cond::Atom(name) => BTreeSet::from([name.clone()]),
        Cond::And(parts) => {
            let mut out = BTreeSet::new();
            for part in parts {
                let sub = atoms(part);
                if sub.contains(FALSE_ATOM) {
                    return BTreeSet::from([FALSE_ATOM.to_string()]);
                }
                out.extend(sub);
            }
            out
        }
        Cond::Or(parts) => {
            if parts.iter().any(|p| matches!(p, Cond::True)) {
                return BTreeSet::new();
            }
            if parts.iter().all(|p| matches!(p, Cond::False)) {
                return BTreeSet::from([FALSE_ATOM.to_string()]);
            }
            BTreeSet::from([format!("c:if:any({})", join_canonical(parts))])
        }
        Cond::Not(inner) => match inner.as_ref() {
            Cond::True => BTreeSet::from([FALSE_ATOM.to_string()]),
            Cond::False => BTreeSet::new(),
            Cond::Atom(name) => BTreeSet::from([format!("c:if:not({name})")]),
            other => BTreeSet::from([format!("c:if:not({})", other.canonical())]),
        },
        Cond::True => BTreeSet::new(),
        Cond::False => BTreeSet::from([FALSE_ATOM.to_string()]),
        Cond::Unparsed(text) => BTreeSet::from([format!("c:if:unparsed({text})")]),
    }
}

/// The [`Variant`] under which `node`'s declarations hold, derived
/// from the preprocessor conditionals enclosing it. Nodes outside any
/// conditional get the agnostic variant.
pub fn variant_for(file: &CFile, node: &Node) -> Variant {
    variant_for_source(&file.source, node)
}

/// [`variant_for`] over bare source text, shared with the C++
/// frontend (the preprocessor conditional node kinds are identical in
/// the tree-sitter-cpp grammar).
pub fn variant_for_source(source: &str, node: &Node) -> Variant {
    variant_for_source_opt(source, node, None)
}

/// [`variant_for_source`] evaluated against compile-command defines
/// (macro names from `-D` minus `-U`, see
/// `strata_core::build::compile_commands::CompileEntry::defined_macros`):
/// atoms naming a defined macro simplify to true before lowering, so
/// `#ifdef FOO` under `-DFOO` imposes no constraint and `#ifndef FOO`
/// becomes unsatisfiable.
pub fn variant_for_source_with_defines(
    source: &str,
    node: &Node,
    defines: &BTreeSet<String>,
) -> Variant {
    variant_for_source_opt(source, node, Some(defines))
}

fn variant_for_source_opt(
    source: &str,
    node: &Node,
    defines: Option<&BTreeSet<String>>,
) -> Variant {
    let mut features = BTreeSet::new();
    let mut child = *node;
    let mut current = node.parent();
    while let Some(parent) = current {
        match parent.kind() {
            "preproc_if" | "preproc_ifdef" => {
                let in_alternative = parent
                    .child_by_field_name("alternative")
                    .is_some_and(|alt| alt.id() == child.id());
                if let Some(cond) = branch_condition(&parent, in_alternative, source) {
                    features.extend(atoms(&eval_cond(&cond, defines)));
                }
            }
            "preproc_elif" => {
                let in_alternative = parent
                    .child_by_field_name("alternative")
                    .is_some_and(|alt| alt.id() == child.id());
                if let Some(cond_node) = parent.child_by_field_name("condition") {
                    let cond = parse_cond(&cond_node, source);
                    let cond = if in_alternative { cond.negated() } else { cond };
                    features.extend(atoms(&eval_cond(&cond, defines)));
                }
            }
            // `preproc_else` carries no condition of its own; the
            // negations are contributed by the `alternative` edges of
            // its parent `preproc_if`/`preproc_elif`/`preproc_ifdef`.
            _ => {}
        }
        child = parent;
        current = parent.parent();
    }
    Variant {
        features,
        ..Variant::default()
    }
}

/// The condition a `preproc_if`/`preproc_ifdef`/`preproc_ifndef`
/// ancestor imposes on the branch containing `child`. `in_alternative`
/// selects the negated condition (the `#elif`/`#else` region).
fn branch_condition(parent: &Node, in_alternative: bool, source: &str) -> Option<Cond> {
    let cond = match parent.kind() {
        "preproc_if" => parent
            .child_by_field_name("condition")
            .map(|n| parse_cond(&n, source)),
        // tree-sitter-c uses `preproc_ifdef` for both `#ifdef` and
        // `#ifndef`; the directive token child distinguishes them.
        "preproc_ifdef" => {
            let negated = parent
                .children(&mut parent.walk())
                .any(|c| c.kind() == "#ifndef");
            parent.child_by_field_name("name").map(|n| {
                let atom = Cond::Atom(node_text(&n, source).to_string());
                if negated {
                    atom.negated()
                } else {
                    atom
                }
            })
        }
        _ => None,
    }?;
    Some(if in_alternative { cond.negated() } else { cond })
}

/// Parse a `#if`/`#elif` condition expression node into a [`Cond`].
fn parse_cond(node: &Node, source: &str) -> Cond {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return Cond::False;
    }
    match node.kind() {
        "preproc_defined" => node
            .children(&mut node.walk())
            .find(|c| c.kind() == "identifier")
            .map(|n| Cond::Atom(node_text(&n, source).to_string()))
            .unwrap_or_else(|| unparsed(node, source)),
        "identifier" => Cond::Atom(node_text(node, source).to_string()),
        "number_literal" => {
            let text = node_text(node, source).trim();
            if text.chars().all(|c| c.is_ascii_digit()) && text.parse::<u64>().unwrap_or(1) == 0 {
                Cond::False
            } else {
                Cond::True
            }
        }
        "unary_expression" => {
            let mut cursor = node.walk();
            let operator = node.children(&mut cursor).find(|c| !c.is_named());
            match operator.map(|n| node_text(&n, source)) {
                Some("!") => node
                    .child_by_field_name("argument")
                    .map(|arg| parse_cond(&arg, source).negated())
                    .unwrap_or_else(|| unparsed(node, source)),
                _ => unparsed(node, source),
            }
        }
        "binary_expression" => {
            let mut cursor = node.walk();
            let operator = node
                .children(&mut cursor)
                .find(|c| !c.is_named())
                .map(|n| node_text(&n, source).to_string());
            let left = node.child_by_field_name("left");
            let right = node.child_by_field_name("right");
            match (operator.as_deref(), left, right) {
                (Some("&&"), Some(l), Some(r)) => {
                    Cond::And(vec![parse_cond(&l, source), parse_cond(&r, source)])
                }
                (Some("||"), Some(l), Some(r)) => {
                    Cond::Or(vec![parse_cond(&l, source), parse_cond(&r, source)])
                }
                _ => unparsed(node, source),
            }
        }
        "parenthesized_expression" => {
            let mut cursor = node.walk();
            let inner = node.named_children(&mut cursor).next();
            inner
                .map(|n| parse_cond(&n, source))
                .unwrap_or_else(|| unparsed(node, source))
        }
        _ => unparsed(node, source),
    }
}

/// Simplify a [`Cond`] against compile-command `defines`: `Atom`s
/// naming a defined macro become [`Cond::True`], and `And`/`Or`/`Not`
/// propagate the simplification (empty `And` → `True`, empty `Or` →
/// `False`). Unparsed expressions and unknown macros are unchanged —
/// they stay conservative opaque atoms. A defined macro counts as true
/// regardless of its `-D` value (the existing bare-identifier≈
/// `defined(X)` approximation extends to values).
fn eval_cond(cond: &Cond, defines: Option<&BTreeSet<String>>) -> Cond {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return Cond::False;
    }
    let Some(defines) = defines else {
        return cond.clone();
    };
    match cond {
        Cond::Atom(name) if defines.contains(name) => Cond::True,
        Cond::And(parts) => {
            let mut out = Vec::with_capacity(parts.len());
            for part in parts {
                match eval_cond(part, Some(defines)) {
                    Cond::False => return Cond::False,
                    Cond::True => {}
                    other => out.push(other),
                }
            }
            match out.len() {
                0 => Cond::True,
                1 => out.pop().unwrap(),
                _ => Cond::And(out),
            }
        }
        Cond::Or(parts) => {
            let mut out = Vec::with_capacity(parts.len());
            for part in parts {
                match eval_cond(part, Some(defines)) {
                    Cond::True => return Cond::True,
                    Cond::False => {}
                    other => out.push(other),
                }
            }
            match out.len() {
                0 => Cond::False,
                1 => out.pop().unwrap(),
                _ => Cond::Or(out),
            }
        }
        Cond::Not(inner) => eval_cond(inner, Some(defines)).negated(),
        other => other.clone(),
    }
}

fn unparsed(node: &Node, source: &str) -> Cond {
    Cond::Unparsed(normalize_ws(node_text(node, source)))
}

fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(src: &str) -> CFile {
        CFile::parse_str(PathBuf::from("t.c"), src.to_string())
    }

    /// Find the first `function_definition` node in the file's tree.
    fn first_function(f: &CFile) -> Node<'_> {
        fn find<'a>(n: Node<'a>) -> Option<Node<'a>> {
            if n.kind() == "function_definition" {
                return Some(n);
            }
            let mut c = n.walk();
            let found = n.children(&mut c).find_map(find);
            found
        }
        find(f.tree.root_node()).expect("function_definition")
    }

    fn features_of(src: &str) -> BTreeSet<String> {
        let f = file(src);
        let node = first_function(&f);
        variant_for(&f, &node).features
    }

    fn features_of_with_defines(src: &str, defines: &[&str]) -> BTreeSet<String> {
        let f = file(src);
        let node = first_function(&f);
        let defines: BTreeSet<String> = defines.iter().map(|d| d.to_string()).collect();
        variant_for_source_with_defines(&f.source, &node, &defines).features
    }

    #[test]
    fn ifdef_requires_bare_macro_name() {
        let feats = features_of("#ifdef FOO\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["FOO".to_string()]));
    }

    #[test]
    fn ifndef_and_else_negate() {
        let feats = features_of("#ifndef FOO\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["c:if:not(FOO)".to_string()]));
        // `#else` under `#ifdef FOO` requires FOO undefined.
        let feats =
            features_of("#ifdef FOO\nint g(void);\n#else\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["c:if:not(FOO)".to_string()]));
        // `#else` under `#ifndef FOO` requires FOO defined -> bare atom.
        let feats =
            features_of("#ifndef FOO\nint g(void);\n#else\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["FOO".to_string()]));
    }

    #[test]
    fn if_expression_ands_defined_terms() {
        let feats =
            features_of("#if defined(A) && defined(B)\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["A".to_string(), "B".to_string()]));
    }

    #[test]
    fn or_and_complex_expressions_become_opaque_atoms() {
        let feats =
            features_of("#if defined(A) || defined(B)\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from(["c:if:any(A,B)".to_string()]));
        let feats = features_of("#if FOO > 1\nint f(void) { return 0; }\n#endif\n");
        assert!(feats.iter().any(|a| a.starts_with("c:if:unparsed(")));
    }

    #[test]
    fn elif_chain_negates_prior_conditions() {
        // In the `#elif C` branch: !A && C.
        let feats = features_of("#if A\nint a;\n#elif C\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(
            feats,
            BTreeSet::from(["c:if:not(A)".to_string(), "C".to_string()])
        );
        // In the `#else` branch: !A && !C.
        let feats = features_of(
            "#if A\nint a;\n#elif C\nint b;\n#else\nint f(void) { return 0; }\n#endif\n",
        );
        assert_eq!(
            feats,
            BTreeSet::from(["c:if:not(A)".to_string(), "c:if:not(C)".to_string()])
        );
    }

    #[test]
    fn nested_conditionals_union() {
        let feats =
            features_of("#ifdef OUTER\n#ifdef INNER\nint f(void) { return 0; }\n#endif\n#endif\n");
        assert_eq!(
            feats,
            BTreeSet::from(["OUTER".to_string(), "INNER".to_string()])
        );
    }

    #[test]
    fn literal_zero_is_unsatisfiable_nonzero_is_free() {
        let feats = features_of("#if 0\nint f(void) { return 0; }\n#endif\n");
        assert_eq!(feats, BTreeSet::from([FALSE_ATOM.to_string()]));
        let f = file("#if 1\nint f(void) { return 0; }\n#endif\n");
        assert!(variant_for(&f, &first_function(&f)).is_agnostic());
    }

    #[test]
    fn unconstrained_function_is_agnostic() {
        let f = file("int f(void) { return 0; }\n");
        assert!(variant_for(&f, &first_function(&f)).is_agnostic());
    }

    #[test]
    fn compile_command_defines_satisfy_ifdef() {
        // `-DFOO` makes `#ifdef FOO` unconditional for this TU.
        let feats =
            features_of_with_defines("#ifdef FOO\nint f(void) { return 0; }\n#endif\n", &["FOO"]);
        assert!(feats.is_empty(), "features: {feats:?}");

        // `#ifndef FOO` under `-DFOO` can never hold.
        let feats =
            features_of_with_defines("#ifndef FOO\nint f(void) { return 0; }\n#endif\n", &["FOO"]);
        assert_eq!(feats, BTreeSet::from([FALSE_ATOM.to_string()]));

        // `#else` under `#ifdef FOO` is the not-defined branch.
        let feats = features_of_with_defines(
            "#ifdef FOO\nint g(void);\n#else\nint f(void) { return 0; }\n#endif\n",
            &["FOO"],
        );
        assert_eq!(feats, BTreeSet::from([FALSE_ATOM.to_string()]));
    }

    #[test]
    fn compile_command_defines_simplify_expressions() {
        // `defined(A) && defined(B)` under `-DA` keeps only `B`.
        let feats = features_of_with_defines(
            "#if defined(A) && defined(B)\nint f(void) { return 0; }\n#endif\n",
            &["A"],
        );
        assert_eq!(feats, BTreeSet::from(["B".to_string()]));

        // `A || B` under `-DA` holds unconditionally.
        let feats =
            features_of_with_defines("#if A || B\nint f(void) { return 0; }\n#endif\n", &["A"]);
        assert!(feats.is_empty(), "features: {feats:?}");

        // `!A` under `-DA` is unsatisfiable.
        let feats = features_of_with_defines(
            "#if !defined(A)\nint f(void) { return 0; }\n#endif\n",
            &["A"],
        );
        assert_eq!(feats, BTreeSet::from([FALSE_ATOM.to_string()]));

        // Macros not in the define set keep their atom constraint —
        // headers may still define them.
        let feats = features_of_with_defines(
            "#ifdef UNKNOWN\nint f(void) { return 0; }\n#endif\n",
            &["A"],
        );
        assert_eq!(feats, BTreeSet::from(["UNKNOWN".to_string()]));
    }
}
