//! Control-flow graph extraction for Rust function bodies.
//!
//! Lowers each `function_item` (free functions and `impl` methods) into a
//! `strata_core::dataflow::FunctionGraph` for data-flow analyses such as
//! reaching definitions (roadmap item 1.7).
//!
//! # Supported subset
//!
//! - Statements: `let` bindings (incl. destructuring patterns),
//!   assignments (`=` and compound ops), expression statements, tail
//!   expressions
//! - Control flow: `if`/`else if`/`else`, `if let`/`while let`, `match`
//!   (incl. guards), `for`, `while`, `loop` (incl. `'a:` labels),
//!   `break`/`continue` (incl. labels), `return`; `if let`/
//!   `while let` conditions include `&&`-chained let conditions
//!   (`let_chain`), whose pattern bindings are modeled
//! - Match-arm guards (`match_pattern`'s `condition` field):
//!   control-flow guards lower to real branches, `let`/`let_chain`
//!   guards bind their patterns, other guards are flat uses
//! - `if`/`while` conditions that are plain expressions are recorded
//!   as [`BranchGuard`]s on their outgoing edges (the false edge gets
//!   the negated guard) for the `branch-pruning` analysis;
//!   `let`/`let_chain` and control-flow conditions stay unguarded
//! - `?` (`try_expression`): the evaluated expression's uses stay in
//!   the current block, which branches to a shared per-graph dead-end
//!   exit block (early return) and a continuation receiving the
//!   statement's definitions — see `docs/decisions/rust-try-cfg-edges.md`
//! - Function parameters (incl. `self`) are entry-block definitions
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - Closure bodies lower to their own `<closure@LINE:COL>` graphs
//!   (parameters are entry definitions; variables the body reads but
//!   does not define are recorded as capture uses of the enclosing
//!   function at the closure expression). `async` blocks lower to
//!   their own `<async@LINE:COL>` graphs the same way. `async`
//!   closures share `closure_expression` and lower to
//!   `<closure@LINE:COL>` graphs like plain closures; nested items
//!   lower to their own graphs via the top-level walk
//!   and bind their names in the enclosing scope, and `use`
//!   declarations bind
//!   their imported names (leaf identifiers, `as` aliases, `self`
//!   items; wildcards bind nothing)
//! - `?` inside macro token trees is detected as an unparsed `"?"`
//!   token and splits like a `try_expression` (all token-tree uses
//!   stay in the pre-split block — uses after the `?` are not
//!   separated); `?` used as attribute-macro syntax is skipped with
//!   the attribute. `?` in
//!   `return`/`break`/`continue` operands splits like anywhere else:
//!   for `break`/`continue` only the success continuation edges to
//!   the loop target — the `?` failure exits the function, not the
//!   loop. Several `?` operators in one expression share a single
//!   exit edge
//! - Labeled `break`/`continue` resolve to the enclosing labeled loop;
//!   labels on non-loop constructs or unknown labels fall back to the
//!   nearest enclosing loop
//! - Destructuring assignment (`(a, b) = t`) binds leaf identifiers;
//!   place expressions inside it are uses
//! - `let ... else` else-branches are modeled as diverging dead-end
//!   branches: they see pre-let state and their fallthrough is dropped
//!   (Rust requires them to diverge)
//! - Format-string captures in the standard format macros
//!   (`format!`, `println!`, `panic!`, `assert*!`, `write!`, etc.) are
//!   counted as uses; captures inside non-format string arguments of
//!   those macros over-approximate
//! - Control-flow expressions in value position (`let x = if ..`,
//!   `x = match ..`, `return if ..`, `for i in if ..`, `match if ..`,
//!   `if if ..` conditions, `break`/`continue` operands) lower to
//!   real branches through `if`/`match`/`for`/`while`/`loop`/`block`
//!   nodes (looking through parentheses), so definitions inside
//!   their arms reach the join — including `block` expressions, whose
//!   bindings ignore block scoping (name-only identity). For a single
//!   simple `let`/assignment target the binding distributes to each
//!   value-producing leaf (`let x = if c { 0 } else { 10 }` defines
//!   `x` per arm with that arm's `DefValue` summary), with a `Top`
//!   fallback at the join for unmodeled values (`loop`/`while`/`for`).
//!   Control-flow expressions nested inside other expressions (call
//!   arguments, binary operands, literals) and `?`-wrapped values
//!   stay straight-line uses
//! - Variable identity is by name only (see `core::dataflow`)

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use strata_core::cfgexpr;
use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, swap_cmp, BasicBlock, BinOp, BranchGuard,
    CallRecord, ConstValue, DefId, DefValue, Definition, ErrorEdge, Expr, ExprUse, FunctionGraph,
    LoopInduction, LoopRegion, PanicCall, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
    VariantRefinement, VariantValue,
};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{node_text, RustFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const CFG_ASSUMPTIONS: &[&str] = &[
    "closure bodies (incl. async closures, which share `closure_expression`) lower to separate <closure@LINE:COL> graphs and async blocks to <async@LINE:COL> graphs; variables read but not defined inside are recorded as capture uses of the enclosing function; nested items lower to their own graphs while binding only their names in the enclosing scope, and use declarations bind imported names (leaf/as-alias/self items; wildcards bind nothing)",
    "`?` splits the path to a shared dead-end exit block, including inside return/break/continue operands (for break/continue only the success continuation reaches the loop target) and inside macro token trees (detected as unparsed `?` tokens; attribute `?` syntax skipped)",
    "labeled break/continue resolve to the enclosing labeled loop; invalid label uses fall back to the nearest enclosing loop",
    "destructuring assignment binds leaf identifiers; place expressions inside it are uses",
    "let-else else-branches are modeled as diverging dead ends; non-diverging fallthrough is dropped",
    "format-string captures in std format macros are uses; non-format string arguments of those macros over-approximate",
    "control-flow expressions in value position lower to branches for if/match/for/while/loop/block nodes (block bindings ignore scoping); nested inside other expressions or under ? they stay straight-line uses",
    "type positions are uses: let/param/closure-param type ascriptions, nested item signatures (fn params/return types, field/variant/const/static/type-alias types and const values), and type arguments in expressions count their type identifiers as uses; method/assoc-fn calls record uses for matching well-known trait names (TRAIT_ITEMS heuristic — over-approximates: inherent methods and unused imports with colliding item names are masked; renamed/glob imports unmatched); signatures inside nested items' bodies stay unrecorded",
    "uppercase-starting pattern identifiers are treated as enum-variant/constant patterns, not bindings",
    "path heads (`HashMap` in `HashMap::new`) count as uses so import/module/type heads are not reported unused; non-head segments stay excluded",
    "variable identity is by name only",
];

/// Extract a CFG for every function item in the file, in source order.
pub fn function_graphs(file: &RustFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by each
/// function's `#[cfg]` attributes. Ungated functions get the agnostic
/// variant; multiple `#[cfg]` attributes are conjoined.
pub fn function_graphs_with_variants(file: &RustFile) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = Vec::new();
    let funcs = crate::callgraph::file_functions(file);
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_item" => {
                let mut graph = build_function(&file.source, node);
                graph.qualifier = funcs
                    .iter()
                    .find(|f| {
                        f.range.start_byte == node.start_byte()
                            && f.range.end_byte == node.end_byte()
                    })
                    .map(|f| f.entity.clone());
                graphs.push((graph, function_variant(file, &node)));
            }
            // `move`/non-`move`/`async` closures share
            // `closure_expression` (tree-sitter-rust has no distinct
            // async-closure node), so async closures lower to
            // `<closure@LINE:COL>` graphs like plain closures.
            "closure_expression" => {
                graphs.push((
                    build_closure(&file.source, node),
                    function_variant(file, &node),
                ));
            }
            "async_block" => {
                graphs.push((
                    build_async_block(&file.source, node),
                    function_variant(file, &node),
                ));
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

/// The [`Variant`] constraints applying file-wide: inner `#![cfg]`
/// attributes on the `source_file` root (crate roots and `mod` files).
/// Per-function and per-item `#[cfg]` gates are not included — see
/// [`function_variant`].
pub fn file_variant(file: &RustFile) -> Variant {
    function_variant(file, &file.tree.root_node())
}

/// The [`Variant`] constraints implied by a `function_item` node's
/// `#[cfg]` attributes — including `cfg`s on enclosing items,
/// `cfg_attr`-applied `cfg`s (guard not modeled), and inner `#![cfg]`
/// attributes. Ungated functions get the agnostic variant; multiple
/// `#[cfg]` attributes are conjoined.
pub fn function_variant(file: &RustFile, node: &Node) -> Variant {
    let mut variant = Variant::agnostic();
    for predicate in file.cfg_predicates_for(node) {
        let derived = cfgexpr::variant_from_expr(&predicate)
            .unwrap_or_else(|| Variant::agnostic().with_feature(format!("cfg({predicate})")));
        variant = variant.merge(&derived).unwrap_or(derived);
    }
    variant
}

fn pos_of(node: &Node) -> SourcePos {
    let p = node.start_position();
    SourcePos {
        row: p.row,
        col: p.column,
    }
}

fn build_function(source: &str, func: Node) -> FunctionGraph {
    let name = func
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| "<anonymous>".to_string());

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);
    // One entry per parameter, in order: simple single-binding
    // patterns record the bound name (matching the entry `Definition`s
    // below); anything else records a positional placeholder call
    // arguments cannot bind to.
    let mut params = Vec::new();

    // Parameters are definitions at function entry.
    if let Some(param_list) = func.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for param in param_list.named_children(&mut cursor) {
            match param.kind() {
                "parameter" => {
                    if let Some(pattern) = param.child_by_field_name("pattern") {
                        let mut defs = b.pattern_defs(pattern);
                        let mut uses = b.pattern_uses_of(pattern);
                        // Type ascriptions (`x: SerializeMap`) name
                        // types in the enclosing scope.
                        if let Some(ty) = param.child_by_field_name("type") {
                            uses.extend(b.uses_of(ty));
                        }
                        params.push(if defs.len() == 1 {
                            let name = defs[0].variable.clone();
                            // `x = x` keeps the incoming environment
                            // value: interprocedural summaries seed
                            // parameter bindings, and analyses without
                            // a seed see `Overdefined` as before.
                            defs[0].value = Some(DefValue::Var(name.clone()));
                            name
                        } else {
                            format!("<param{}>", params.len())
                        });
                        if !defs.is_empty() || !uses.is_empty() {
                            b.emit(Statement {
                                uses,
                                defs,
                                ..Default::default()
                            });
                        }
                    }
                }
                k if k.contains("self") => {
                    params.push("self".to_string());
                    let mut def = b.def("self", pos_of(&param));
                    def.value = Some(DefValue::Var("self".to_string()));
                    b.emit(Statement {
                        uses: vec![],
                        defs: vec![def],

                        expr_uses: Vec::new(),

                        ..Default::default()
                    });
                }
                _ => params.push(format!("<param{}>", params.len())),
            }
        }
    }

    if let Some(body) = func.child_by_field_name("body") {
        b.gen_seq(body);
        record_tail_return(&mut b, body, source);
    }

    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        branches: b.branches,
        error_edges: b.error_edges,
        inductions: b.inductions,
        variant_refinements: b.variant_refinements,
        propagation_exits: b.exit_block.into_iter().collect(),
        ..Default::default()
    }
}

/// Build a graph for a `closure_expression` (`|params| body`, incl.
/// `move`). Parameters are entry definitions; a block body lowers
/// like a function body, an expression body contributes uses.
/// Named `<closure@LINE:COL>`.
fn build_closure(source: &str, closure: Node) -> FunctionGraph {
    let p = closure.start_position();
    let name = format!("<closure@{}:{}>", p.row + 1, p.column + 1);

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);
    let mut params = Vec::new();

    // `closure_parameters` children are bare patterns (`|x|`,
    // `|(a, b)|`) or typed `parameter` nodes (`|x: i32|`).
    if let Some(param_list) = closure.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for param in param_list.named_children(&mut cursor) {
            let pattern = if param.kind() == "parameter" {
                param.child_by_field_name("pattern")
            } else {
                Some(param)
            };
            if let Some(pattern) = pattern {
                let mut defs = b.pattern_defs(pattern);
                let mut uses = b.pattern_uses_of(pattern);
                if let Some(ty) = param.child_by_field_name("type") {
                    uses.extend(b.uses_of(ty));
                }
                params.push(if defs.len() == 1 {
                    let name = defs[0].variable.clone();
                    defs[0].value = Some(DefValue::Var(name.clone()));
                    name
                } else {
                    format!("<param{}>", params.len())
                });
                if !defs.is_empty() || !uses.is_empty() {
                    b.emit(Statement {
                        uses,
                        defs,
                        ..Default::default()
                    });
                }
            }
        }
    }

    if let Some(body) = closure.child_by_field_name("body") {
        if body.kind() == "block" {
            b.gen_seq(body);
            record_tail_return(&mut b, body, source);
        } else {
            // Expression bodies go through `gen_expr` so control-flow
            // expressions (`match`/`if`/loops) lower to real branches —
            // a flat `uses_of` would record pattern bindings as uses
            // with no definitions, producing phantom capture uses on
            // the enclosing function.
            b.gen_expr(body);
            // An expression body is the closure's return value; emit
            // it on the surviving path (a diverging body has none).
            if b.current.is_some() {
                let rv = ReturnValue {
                    expr: expr_summary(body, source),
                    unit: false,
                    pos: pos_of(&body),
                };
                b.emit(Statement {
                    returns: vec![rv],
                    ..Default::default()
                });
            }
        }
    }

    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        deferred: true,
        branches: b.branches,
        error_edges: b.error_edges,
        inductions: b.inductions,
        variant_refinements: b.variant_refinements,
        propagation_exits: b.exit_block.into_iter().collect(),
        ..Default::default()
    }
}

/// Build a graph for an `async_block` (`async { .. }`,
/// `async move { .. }`): the body lowers like a function body;
/// variables it reads but does not define are uses without
/// definitions here and capture uses of the enclosing function.
/// Named `<async@LINE:COL>`.
fn build_async_block(source: &str, node: Node) -> FunctionGraph {
    let p = node.start_position();
    let name = format!("<async@{}:{}>", p.row + 1, p.column + 1);

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);

    // `async`/`move` are keyword children; the `block` holds the body.
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "block" {
            b.gen_seq(child);
            record_tail_return(&mut b, child, source);
        }
    }

    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        deferred: true,
        branches: b.branches,
        error_edges: b.error_edges,
        inductions: b.inductions,
        variant_refinements: b.variant_refinements,
        propagation_exits: b.exit_block.into_iter().collect(),
        ..Default::default()
    }
}

/// Variables a closure/async graph reads but does not define — the
/// captures the enclosing function must treat as used. The child graph
/// is rebuilt here so nested deferred contexts propagate their own
/// captures upward through the same path.
fn closure_capture_uses(node: Node, source: &str) -> Vec<VariableUse> {
    let graph = match node.kind() {
        "closure_expression" => build_closure(source, node),
        "async_block" => build_async_block(source, node),
        _ => return Vec::new(),
    };
    // A use is a capture when no definition inside the deferred graph
    // reaches it — this keeps locals (including later assignments like
    // `frame = ...`) local while still capturing variables read before
    // any in-closure definition.
    let mut seen = HashSet::new();
    reaching_definitions(&graph)
        .into_iter()
        .filter(|r| r.reaching.is_empty())
        .filter(|r| seen.insert(r.variable.clone()))
        .map(|r| VariableUse {
            variable: r.variable,
            pos: r.use_pos,
        })
        .collect()
}

#[derive(Clone, Copy)]
struct LoopCtx {
    break_target: usize,
    continue_target: usize,
}

struct CfgBuilder<'a> {
    source: &'a str,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`break`/`continue`/diverging construct).
    current: Option<usize>,
    next_def: usize,
    loop_stack: Vec<LoopCtx>,
    /// Label name → break/continue targets of the enclosing labeled
    /// loop. Entries live only while that loop's body is generated.
    label_targets: HashMap<String, LoopCtx>,
    /// Shared dead-end block that `?` early returns edge to: no
    /// statements, no successors. Created lazily on first use.
    exit_block: Option<usize>,
    /// Call records collected by [`Self::uses_of`] since the last
    /// emitted statement; drained into `Statement::calls` by
    /// [`Self::emit`].
    pending_calls: Vec<CallRecord>,
    /// Conditional edges annotated with their guard expressions
    /// (roadmap 2.2 branch guards), consumed by `branch-pruning`.
    branches: Vec<BranchGuard>,
    /// Edges taken on the `?` error path (capability X9 first slice):
    /// `from -> to` where `to` is the shared early-return exit block.
    error_edges: Vec<ErrorEdge>,
    /// Canonical `for i in a..b` induction bounds recognized while
    /// lowering (capability X10 first slice).
    inductions: Vec<LoopInduction>,
    /// Variant-state refinements pinned by `match`/`if let`/`while
    /// let` patterns at dedicated arm/body block entries (capability
    /// X12 narrowing slice).
    variant_refinements: Vec<VariantRefinement>,
    /// A definition awaiting its value while a control-flow value
    /// expression lowers (`let x = if ..`, `x = match ..`): each
    /// leaf that produces the value emits `x = <leaf summary>` in its
    /// own block, so arm results carry per-arm `DefValue`s instead of
    /// a single `Top` join definition. The `Cell` flag records whether
    /// any leaf fired; the binding site emits a fallback definition
    /// only when none did (e.g. `loop`/`while` values, which are
    /// unmodeled). `None` everywhere outside value-position lowering.
    pending_result: Option<(Definition, Rc<Cell<bool>>)>,
}

impl<'a> CfgBuilder<'a> {
    fn new(source: &'a str) -> Self {
        CfgBuilder {
            source,
            blocks: Vec::new(),
            current: None,
            next_def: 0,
            loop_stack: Vec::new(),
            label_targets: HashMap::new(),
            exit_block: None,
            pending_calls: Vec::new(),
            branches: Vec::new(),
            error_edges: Vec::new(),
            inductions: Vec::new(),
            variant_refinements: Vec::new(),
            pending_result: None,
        }
    }

    fn new_block(&mut self) -> usize {
        let id = self.blocks.len();
        self.blocks.push(BasicBlock {
            id,
            statements: Vec::new(),
            successors: Vec::new(),
        });
        id
    }

    fn def(&mut self, variable: &str, pos: SourcePos) -> Definition {
        let id = self.next_def;
        self.next_def += 1;
        Definition {
            id: DefId(id),
            variable: variable.to_string(),
            pos,
            value: None,
            rhs_is_call: false,
            uninitialized: false,
        }
    }

    /// Append a statement to the current block, if the path is live.
    /// Call records gathered while computing the statement's uses
    /// attach here; on a dead path they are discarded with it.
    fn emit(&mut self, mut stmt: Statement) {
        stmt.calls = std::mem::take(&mut self.pending_calls);
        if let Some(c) = self.current {
            self.blocks[c].statements.push(stmt);
        }
    }

    fn edge(&mut self, from: usize, to: usize) {
        self.blocks[from].successors.push(to);
    }

    /// Record a conditional edge guarded by `guard`: taking `from ->
    /// to` requires the guard to hold. The sibling edge gets the
    /// negated guard so a statically-known condition prunes exactly
    /// one side.
    fn edge_guarded(&mut self, from: usize, to: usize, guard: &Expr) {
        self.edge(from, to);
        self.branches.push(BranchGuard {
            from,
            to,
            guard: guard.clone(),
        });
    }

    /// Summarize an `if`/`while` condition into a guard [`Expr`] for
    /// branch pruning. Only plain expression conditions qualify:
    /// `let`/`let_chain` conditions carry pattern semantics and
    /// control-flow conditions (`if if ..`) lower to real branches
    /// whose value is not a simple expression — both return `None`,
    /// as do conditions the syntactic summarizer cannot express.
    fn guard_expr(&self, cond: Node) -> Option<Expr> {
        if matches!(cond.kind(), "let_condition" | "let_chain") {
            return None;
        }
        rhs_value(cond, self.source).map(def_to_expr)
    }

    /// Record a [`VariantRefinement`] pinning `variable` to `variant`
    /// at `block`'s entry (X12 narrowing): the block must be dedicated
    /// to a single pattern-matched arm/body entry so every path into
    /// it carries the refinement.
    fn refine_variant(&mut self, block: usize, variable: &str, variant: VariantValue) {
        self.variant_refinements.push(VariantRefinement {
            block,
            variable: variable.to_string(),
            variant,
        });
    }

    /// `panic!`/`todo!`/`unimplemented!`/`unreachable!` never return:
    /// edge the live path to the shared exit block as error flow (X9)
    /// and kill it. No-op on a dead path or for other nodes.
    fn diverging_macro_exit(&mut self, node: Node) {
        if !diverging_macro(node, self.source) {
            return;
        }
        if let Some(c) = self.current {
            let exit = self.exit_block();
            self.edge(c, exit);
            self.error_edges.push(ErrorEdge {
                from: c,
                to: exit,
                panic_calls: None,
            });
        }
        self.current = None;
    }

    /// Record a may-panic edge from the live block to the shared
    /// exit block, deduplicated: several panic sites in one block
    /// share a single `successors` entry and `ErrorEdge` record.
    /// Assert-style producers cannot be variant-suppressed, so an
    /// existing successor downgrades any panic-only record for the
    /// edge — the group must stay reportable.
    fn may_exit_edge(&mut self) {
        let Some(c) = self.current else { return };
        let exit = self.exit_block();
        if self.blocks[c].successors.contains(&exit) {
            for e in &mut self.error_edges {
                if e.from == c && e.to == exit {
                    e.panic_calls = None;
                }
            }
            return;
        }
        self.edge(c, exit);
        self.error_edges.push(ErrorEdge {
            from: c,
            to: exit,
            panic_calls: None,
        });
    }

    /// `assert!`/`assert_eq!`/`assert_ne!`/`debug_assert!`/
    /// `debug_assert_eq!`/`debug_assert_ne!` panic when their
    /// condition fails: edge the live path to the shared exit block
    /// as error flow (X9) without killing it — the success path
    /// continues. No-op for other nodes.
    fn panic_macro_edge(&mut self, node: Node) {
        if panic_macro(node, self.source) {
            self.may_exit_edge();
        }
    }

    /// `.unwrap()`/`.expect()`/`.unwrap_err()`/`.expect_err()` calls
    /// may panic on the "wrong" variant: edge the live path to the
    /// shared exit block as error flow (X9) without killing it — the
    /// success path continues normally. Spelling-based like variant
    /// tracking: any receiver counts (these methods panic on
    /// `Err`/`None`/poisoned locks etc. regardless of type). Each
    /// call is recorded on the edge's `panic_calls` so consumers can
    /// suppress the edge when variant state proves every call safe.
    fn panic_method_edges(&mut self, node: Node) {
        let mut calls = Vec::new();
        panic_method_calls(node, self.source, &mut calls);
        let mut token_calls = Vec::new();
        panic_token_calls(node, self.source, &mut token_calls);
        if calls.is_empty() && token_calls.is_empty() {
            return;
        }
        let Some(c) = self.current else { return };
        let exit = self.exit_block();
        if !self.blocks[c].successors.contains(&exit) {
            self.edge(c, exit);
        }
        let mut panic_calls: Vec<PanicCall> = calls
            .iter()
            .map(|&call| panic_call_info(call, self.source))
            .collect();
        panic_calls.extend(token_calls);
        // Fold into an existing panic-only record for this edge when
        // present — the hook runs per visited node so the same call
        // sites can be collected more than once (deduplicated on
        // insert). A record shared with other producers
        // (`panic_calls: None`) is left alone; the (from, to) group
        // then stays unsuppressible.
        if let Some(rec) = self
            .error_edges
            .iter_mut()
            .find(|e| e.from == c && e.to == exit && e.panic_calls.is_some())
        {
            let existing = rec.panic_calls.as_mut().unwrap();
            for pc in panic_calls {
                if !existing.contains(&pc) {
                    existing.push(pc);
                }
            }
        } else {
            panic_calls.dedup();
            self.error_edges.push(ErrorEdge {
                from: c,
                to: exit,
                panic_calls: Some(panic_calls),
            });
        }
    }

    /// The shared dead-end block `?` early returns edge to.
    fn exit_block(&mut self) -> usize {
        if let Some(b) = self.exit_block {
            return b;
        }
        let b = self.new_block();
        self.exit_block = Some(b);
        b
    }

    /// Split the live path for a `?` operator: the current block
    /// gains edges to the shared exit block (early return) and to a
    /// fresh continuation block, which becomes `current`. Returns the
    /// continuation id — the point subsequent control flow branches
    /// from. Requires a live path.
    fn try_split(&mut self) -> usize {
        let c = self.current.expect("try_split requires a live path");
        let exit = self.exit_block();
        let cont = self.new_block();
        self.edge(c, exit);
        self.edge(c, cont);
        self.error_edges.push(ErrorEdge {
            from: c,
            to: exit,
            panic_calls: None,
        });
        self.current = Some(cont);
        cont
    }

    /// Emit a statement whose evaluated expression may contain `?`.
    /// Without `?` this is a plain `emit`; with `?` the uses land in
    /// the current block, which splits to the exit block and a
    /// continuation receiving the defs — definitions are only visible
    /// on the success path. Recorded expression uses observe the same
    /// program point as `uses`, so they travel with them.
    fn emit_with_try(
        &mut self,
        uses: Vec<VariableUse>,
        expr_uses: Vec<ExprUse>,
        defs: Vec<Definition>,
        has_try: bool,
    ) {
        if !has_try {
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
            return;
        }
        if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
            self.emit(Statement {
                uses,
                expr_uses,
                defs: vec![],

                ..Default::default()
            });
        }
        if self.current.is_none() {
            return;
        }
        self.try_split();
        if !defs.is_empty() {
            self.emit(Statement {
                uses: vec![],
                defs,
                ..Default::default()
            });
        }
    }

    /// Definitions a value-position leaf expression contributes to a
    /// pending result binding (`let x = if c { <leaf> } else { .. }`):
    /// the leaf's summarized RHS becomes `x`'s definition in this
    /// block. Marks the binding as emitted so the join skips its
    /// fallback definition.
    fn result_defs(&mut self, node: Node) -> Vec<Definition> {
        let Some((def, emitted)) = self.pending_result.clone() else {
            return Vec::new();
        };
        let mut d = def;
        d.value = rhs_value(node, self.source);
        d.rhs_is_call = is_bare_call(node);
        emitted.set(true);
        vec![d]
    }

    /// If `node` carries a `'a:` label, record its break/continue
    /// targets so labeled jumps inside the loop body resolve to this
    /// loop rather than the innermost one. Returns the label name for
    /// later removal via [`Self::unregister_loop_label`].
    fn register_loop_label(&mut self, node: Node, ctx: LoopCtx) -> Option<String> {
        let name = label_name(node, self.source);
        if let Some(n) = &name {
            self.label_targets.insert(n.clone(), ctx);
        }
        name
    }

    fn unregister_loop_label(&mut self, name: Option<String>) {
        if let Some(n) = name {
            self.label_targets.remove(&n);
        }
    }

    /// Process all named children of a block-like node in order.
    /// Only the last child can yield the block's value, so a pending
    /// result binding stays armed for it alone; earlier children
    /// (and an empty block, which yields `()`) see none.
    fn gen_seq(&mut self, container: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let children: Vec<Node> = container.named_children(&mut container.walk()).collect();
        let saved = self.pending_result.take();
        let last = children.len().saturating_sub(1);
        for (i, child) in children.into_iter().enumerate() {
            if self.current.is_none() {
                // Dead fallthrough: lower remaining siblings into an
                // unreachable orphan block so post-terminator dead
                // code stays visible to `unreachable-blocks` (edges
                // leaving unreachable blocks are pruned afterwards).
                self.current = Some(self.new_block());
            }
            if i == last {
                self.pending_result = saved.clone();
            }
            self.gen_node(child);
        }
        self.pending_result = None;
    }

    fn gen_node(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "let_declaration" => self.gen_let(node),
            "expression_statement" => {
                if let Some(expr) = first_named_child(node) {
                    self.gen_expr(expr);
                }
            }
            "if_expression" => self.gen_if(node),
            "match_expression" => self.gen_match(node),
            "for_expression" => self.gen_for(node),
            "while_expression" => self.gen_while(node),
            "loop_expression" => self.gen_loop(node),
            "return_expression" => self.gen_return(node),
            "break_expression" | "continue_expression" => self.gen_jump(node),
            "assignment_expression" | "compound_assignment_expr" => self.gen_assign(node),
            "block" => self.gen_seq(node),
            k if is_item_or_comment(k) => self.gen_item(node),
            _ => {
                // Tail expression or other statement-level expression.
                let uses = self.uses_of(node);
                let expr_uses = self.expr_uses_of(node);
                let defs = self.result_defs(node);
                self.emit_with_try(uses, expr_uses, defs, contains_try(node));
                self.diverging_macro_exit(node);
                self.panic_macro_edge(node);
                self.panic_method_edges(node);
            }
        }
    }

    /// Nested items bind their name in the enclosing scope; the item
    /// bodies themselves lower to their own graphs via the top-level
    /// walk in [`function_graphs_with_variants`]. `use` declarations
    /// bind their imported names and `extern crate` binds its alias
    /// (or crate name); `impl` blocks, `macro_rules!`, and comments
    /// bind no modeled definition.
    fn gen_item(&mut self, node: Node) {
        if node.kind() == "use_declaration" {
            let mut names = Vec::new();
            if let Some(arg) = node.child_by_field_name("argument") {
                use_bound_names(arg, self.source, &mut names);
            }
            let defs: Vec<Definition> = names
                .iter()
                .map(|(name, pos)| self.def(name, *pos))
                .collect();
            if !defs.is_empty() {
                self.emit(Statement {
                    uses: vec![],
                    defs,
                    ..Default::default()
                });
            }
            return;
        }
        if node.kind() == "extern_crate_declaration" {
            // `extern crate a as b;` binds `b`; otherwise `a`.
            let name_node = node
                .child_by_field_name("alias")
                .or_else(|| node.child_by_field_name("name"));
            if let Some(name) = name_node {
                let d = self.def(node_text(&name, self.source), pos_of(&name));
                self.emit(Statement {
                    uses: vec![],
                    defs: vec![d],

                    expr_uses: Vec::new(),

                    ..Default::default()
                });
            }
            return;
        }
        let binds = matches!(
            node.kind(),
            "function_item"
                | "struct_item"
                | "enum_item"
                | "union_item"
                | "trait_item"
                | "mod_item"
                | "const_item"
                | "static_item"
                | "type_item"
        );
        if !binds {
            return;
        }
        // Signature/type positions of the item evaluate in the
        // enclosing scope at definition time: parameter and return
        // types, field/variant types, const/static type ascriptions
        // and values, and type-alias right-hand sides are uses. The
        // item's own name is skipped (it is the bound definition), as
        // are function bodies (separate graphs — signatures inside
        // them stay unrecorded).
        let mut uses = Vec::new();
        if node.kind() == "function_item" {
            for child in node.named_children(&mut node.walk()) {
                match child.kind() {
                    "identifier" | "block" => {}
                    "parameters" => {
                        for p in child.named_children(&mut child.walk()) {
                            if let Some(t) = p.child_by_field_name("type") {
                                uses.extend(self.uses_of(t));
                            }
                        }
                    }
                    _ => uses.extend(self.uses_of(child)),
                }
            }
        } else {
            let name = node.child_by_field_name("name");
            for child in node.named_children(&mut node.walk()) {
                if Some(child) != name {
                    uses.extend(self.uses_of(child));
                }
            }
        }
        if let Some(name) = node.child_by_field_name("name") {
            let d = self.def(node_text(&name, self.source), pos_of(&name));
            self.emit(Statement {
                uses,
                defs: vec![d],

                expr_uses: Vec::new(),

                ..Default::default()
            });
        } else if !uses.is_empty() {
            self.emit(Statement {
                uses,
                ..Default::default()
            });
        }
    }

    /// Handle an expression in statement/tail position.
    fn gen_expr(&mut self, expr: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match expr.kind() {
            "if_expression" => self.gen_if(expr),
            "match_expression" => self.gen_match(expr),
            "for_expression" => self.gen_for(expr),
            "while_expression" => self.gen_while(expr),
            "loop_expression" => self.gen_loop(expr),
            "return_expression" => self.gen_return(expr),
            "break_expression" | "continue_expression" => self.gen_jump(expr),
            "assignment_expression" | "compound_assignment_expr" => self.gen_assign(expr),
            "macro_invocation" => {
                // Uses come from the argument token tree only; the macro
                // name itself is not a variable use. The invocation still
                // yields a value, so a pending result binding (`let x =
                // if .. { m!() } else { .. }`, match arms) binds here —
                // except unconditionally-diverging macros, which never
                // produce a value.
                let tt = expr
                    .children(&mut expr.walk())
                    .find(|c| c.kind() == "token_tree");
                let uses = tt.map(|t| self.uses_of(t)).unwrap_or_default();
                let expr_uses = tt.map(|t| self.expr_uses_of(t)).unwrap_or_default();
                let diverging = diverging_macro(expr, self.source);
                let defs = if diverging {
                    Vec::new()
                } else {
                    self.result_defs(expr)
                };
                self.emit_with_try(uses, expr_uses, defs, contains_try(expr));
                // `panic!`/`todo!`/`unimplemented!`/`unreachable!`
                // never return: edge to the shared exit block as error
                // flow (X9) and kill the path (post-macro code lowers
                // into unreachable orphan blocks, like post-`return`).
                if diverging {
                    self.diverging_macro_exit(expr);
                }
                self.panic_macro_edge(expr);
                // `x.unwrap()` inside the argument token tree is flat
                // tokens, not a `call_expression` — scan for it so
                // the may-panic edge is still recorded (X9).
                self.panic_method_edges(expr);
            }
            "block" => self.gen_seq(expr),
            k if is_item_or_comment(k) => {}
            _ => {
                let uses = self.uses_of(expr);
                let expr_uses = self.expr_uses_of(expr);
                let defs = self.result_defs(expr);
                self.emit_with_try(uses, expr_uses, defs, contains_try(expr));
                self.panic_method_edges(expr);
            }
        }
    }

    fn gen_let(&mut self, node: Node) {
        // A `let` never yields a value: a pending result binding
        // reaching here belongs to an outer value block whose tail is
        // this declaration (`{ let y = 1; }` yields `()`), so drop it.
        self.pending_result = None;
        let value = node.child_by_field_name("value");
        let pattern = node.child_by_field_name("pattern");
        let mut defs = pattern.map(|p| self.pattern_defs(p)).unwrap_or_default();
        let mut pat_uses = pattern.map(|p| self.pattern_uses_of(p)).unwrap_or_default();
        // `let x;` binds without a value: definite-initialization means
        // no use can observe the binding before a later assignment
        // records its own definition, so emitting one here would only
        // produce a phantom dead store.
        if value.is_none() && node.child_by_field_name("alternative").is_none() {
            defs.clear();
        }
        // Type ascriptions (`let x: Option<T> = ..`) name types in
        // the enclosing scope; they evaluate at the declaration.
        if let Some(ty) = node.child_by_field_name("type") {
            pat_uses.extend(self.uses_of(ty));
        }
        // X12 narrowing: `let PAT = var else ..` pins the scrutinee's
        // variant on the post-let continuation — the else diverges,
        // so every path into it passed the pattern test.
        let narrow = let_else_narrowing(pattern, value, self.source);
        // `let x = <literal|ident>` (incl. `mut`/`ref` wrappers):
        // record the summarized RHS for constant propagation.
        if defs.len() == 1 {
            if let (Some(p), Some(v)) = (pattern, value) {
                if simple_pattern_name(p, self.source).as_deref() == Some(defs[0].variable.as_str())
                {
                    defs[0].value = rhs_value(v, self.source);
                    defs[0].rhs_is_call = is_bare_call(v);
                }
            }
        }

        // A control-flow value (`let x = if ..`, `let x = match ..`,
        // `let x = { .. }`) lowers to real branches; for a single
        // simple binding the pattern definition is distributed to
        // each value-producing leaf so arm results carry their own
        // `DefValue` summaries, with a `Top` fallback at the join
        // when no leaf fires (`loop`/`while`/`for` values are
        // unmodeled). `?` operators inside are modeled per statement,
        // so no extra split is needed.
        if let Some(v) = value.and_then(value_expr) {
            let bindable = defs.len() == 1
                && pattern.is_some_and(|p| {
                    simple_pattern_name(p, self.source).as_deref()
                        == Some(defs[0].variable.as_str())
                });
            let result = bindable.then(|| (defs[0].clone(), Rc::new(Cell::new(false))));
            if result.is_some() {
                self.pending_result = result.clone();
            }
            self.gen_expr(v);
            self.pending_result = None;
            // Leaves that fired already bound the variable on their
            // paths; the join only needs the fallback definition.
            let defs = if result.is_some_and(|(_, emitted)| emitted.get()) {
                Vec::new()
            } else {
                defs
            };
            let Some(c) = self.current else { return };
            let Some(alt) = node.child_by_field_name("alternative") else {
                if !defs.is_empty() || !pat_uses.is_empty() {
                    self.emit(Statement {
                        uses: pat_uses,
                        defs,
                        ..Default::default()
                    });
                }
                return;
            };
            self.let_else_tail(c, alt, defs, pat_uses, narrow.clone());
            return;
        }

        let mut uses = value.map(|v| self.uses_of(v)).unwrap_or_default();
        uses.extend(pat_uses);
        let expr_uses = value.map(|v| self.expr_uses_of(v)).unwrap_or_default();
        let has_try = value.is_some_and(contains_try);

        let Some(alt) = node.child_by_field_name("alternative") else {
            self.emit_with_try(uses, expr_uses, defs, has_try);
            if let Some(v) = value {
                self.panic_method_edges(v);
            }
            return;
        };

        // `let PAT = EXPR else { ... };` — the else block runs when the
        // pattern does not match and must diverge. Split the statement
        // so pattern defs land on a continuation block: the else branch
        // (a dead end) then sees pre-let state.
        self.emit_with_try(uses, expr_uses, vec![], has_try);
        if let Some(v) = value {
            self.panic_method_edges(v);
        }
        let Some(c) = self.current else { return };
        self.let_else_tail(c, alt, defs, Vec::new(), narrow);
    }

    /// Shared tail of `gen_let` for `let ... else`: `c` is the
    /// post-value block the else branch and the definition
    /// continuation both leave from. `narrow` pins a scrutinee
    /// variable to its matched variant on the continuation entry
    /// (X12 narrowing — the else diverges, so every path into `cont`
    /// passed the pattern test).
    fn let_else_tail(
        &mut self,
        c: usize,
        alt: Node,
        defs: Vec<Definition>,
        uses: Vec<VariableUse>,
        narrow: Option<(String, VariantValue)>,
    ) {
        let cont = self.new_block();
        self.edge(c, cont);
        if let Some((var, variant)) = narrow {
            self.refine_variant(cont, &var, variant);
        }
        self.current = Some(cont);
        if !defs.is_empty() || !uses.is_empty() {
            self.emit(Statement {
                uses,
                defs,
                ..Default::default()
            });
        }

        let else_b = self.new_block();
        self.edge(c, else_b);
        self.current = Some(else_b);
        self.gen_seq(alt);
        // The else block must diverge; if it falls through anyway
        // (invalid Rust) the path is dropped. Restore the
        // post-let continuation regardless of how the else block ended.
        self.current = Some(cont);
    }

    fn gen_assign(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let left = node.child_by_field_name("left");
        let right = node.child_by_field_name("right");

        // Detect compound assignment (`+=`, `-=`, ...) vs plain `=`.
        // `compound_assignment_expr` carries the operator in its
        // `operator` field; arithmetic ops map to a [`BinOp`] so the
        // def can record a value summary — bitwise/shift ops have no
        // `Expr` spelling.
        let (compound, compound_op) = match node.child_by_field_name("operator") {
            Some(op) => {
                let t = node_text(&op, self.source);
                let binop = match t {
                    "+=" => Some(BinOp::Add),
                    "-=" => Some(BinOp::Sub),
                    "*=" => Some(BinOp::Mul),
                    "/=" => Some(BinOp::Div),
                    "%=" => Some(BinOp::Rem),
                    _ => None,
                };
                (true, binop)
            }
            None => (false, None),
        };

        // `place_uses` are assignee place evaluations (`a[i]`,
        // destructure place expressions); `read_uses` is the compound
        // target read (`x += e` reads `x`); `defs` bind the targets.
        // Place evaluation precedes the RHS; the target read/write
        // happens after it. `place_expr_uses` records compound
        // expressions inside place evaluations (`a[i + 1] = e`).
        let mut place_uses = Vec::new();
        let mut place_expr_uses = Vec::new();
        let mut read_uses = Vec::new();
        let mut defs = Vec::new();

        if let Some(l) = left {
            if l.kind() == "identifier" {
                if compound {
                    // `x += e` reads x before redefining it.
                    read_uses.push(VariableUse {
                        variable: node_text(&l, self.source).to_string(),
                        pos: pos_of(&l),
                    });
                }
                defs.push(self.def(node_text(&l, self.source), pos_of(&l)));
            } else if !compound && matches!(l.kind(), "tuple_expression" | "array_expression") {
                // Destructuring assignment (`(a, b) = t`): leaf
                // identifiers bind; place expressions are uses.
                self.destructure_lhs(l, &mut place_uses, &mut place_expr_uses, &mut defs);
            } else {
                // Complex place expression (`x.f`, `x[i]`, `*p`): the
                // place is evaluated (uses) but defines no local var.
                place_uses.extend(self.uses_of(l));
                place_expr_uses.extend(self.expr_uses_of(l));
            }
        }

        // A control-flow RHS (`x = if ..`, `x = match ..`) lowers to
        // real branches; a single identifier target distributes to
        // each value-producing leaf like `let` does, with a `Top`
        // fallback at the join.
        if let Some(v) = right.and_then(value_expr) {
            let left_try = left.is_some_and(contains_try);
            if !place_uses.is_empty() || !place_expr_uses.is_empty() || left_try {
                self.emit_with_try(place_uses, place_expr_uses, vec![], left_try);
            }
            let result = (!compound && defs.len() == 1)
                .then(|| (defs[0].clone(), Rc::new(Cell::new(false))));
            if result.is_some() {
                self.pending_result = result.clone();
            }
            self.gen_expr(v);
            self.pending_result = None;
            let defs = if result.is_some_and(|(_, emitted)| emitted.get()) {
                Vec::new()
            } else {
                defs
            };
            if !read_uses.is_empty() || !defs.is_empty() {
                self.emit(Statement {
                    uses: read_uses,
                    defs,

                    expr_uses: Vec::new(),

                    ..Default::default()
                });
            }
            return;
        }

        let mut uses = place_uses;
        uses.extend(read_uses);
        let mut expr_uses = place_expr_uses;
        if let Some(r) = right {
            uses.extend(self.uses_of(r));
            expr_uses.extend(self.expr_uses_of(r));
        }
        // `x = <literal|ident>`: record the summarized RHS for
        // constant propagation (plain identifier targets only).
        if !compound && defs.len() == 1 {
            if let (Some(l), Some(r)) = (left, right) {
                if l.kind() == "identifier" {
                    defs[0].value = rhs_value(r, self.source);
                    defs[0].rhs_is_call = is_bare_call(r);
                }
            }
        }
        // `x += e` reads `x`: record the value as `x + e` when the op
        // is arithmetic and the RHS summarizes, so constant
        // propagation and loop-induction see the same shape as the
        // spelled-out `x = x + e`.
        if compound && defs.len() == 1 {
            if let (Some(l), Some(r), Some(op)) = (left, right, compound_op) {
                if l.kind() == "identifier" {
                    if let Some(e) = expr_summary(r, self.source) {
                        defs[0].value = Some(DefValue::Expr(Expr::Binary {
                            op,
                            lhs: Box::new(Expr::Var(node_text(&l, self.source).to_string())),
                            rhs: Box::new(e),
                        }));
                    }
                }
            }
        }
        self.emit_with_try(uses, expr_uses, defs, contains_try(node));
    }

    /// Collect definitions and uses from a destructuring-assignment
    /// left side. `identifier` leaves bind (except `_`); nested
    /// tuple/array/parenthesized expressions recurse; anything else is
    /// a place expression whose evaluation is a use.
    fn destructure_lhs(
        &mut self,
        node: Node,
        uses: &mut Vec<VariableUse>,
        expr_uses: &mut Vec<ExprUse>,
        defs: &mut Vec<Definition>,
    ) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "identifier" => {
                    let name = node_text(&child, self.source);
                    if name != "_" {
                        defs.push(self.def(name, pos_of(&child)));
                    }
                }
                "tuple_expression" | "array_expression" | "parenthesized_expression" => {
                    self.destructure_lhs(child, uses, expr_uses, defs);
                }
                _ => {
                    uses.extend(self.uses_of(child));
                    expr_uses.extend(self.expr_uses_of(child));
                }
            }
        }
    }

    /// `if` / `else if` / `else`, including `if let` conditions.
    fn gen_if(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        // A pending result binding belongs to the arms, not the
        // condition: park it for the arm bodies and clear it while
        // the condition lowers.
        let result = self.pending_result.take();
        let (cond_uses, cond_expr_uses, pat_defs, cond_try) = self.condition_parts(node);

        // A control-flow condition (`if if ..`, `if match ..`) lowers
        // to real branches; the then/else edges leave its join. `?`
        // operators inside are modeled per statement.
        let cond_node = node.child_by_field_name("condition");
        let value_cond = cond_node.and_then(value_expr);
        let src = if let Some(v) = value_cond {
            self.gen_expr(v);
            match self.current {
                Some(j) => j,
                None => return,
            }
        } else {
            self.emit(Statement {
                uses: cond_uses,
                expr_uses: cond_expr_uses,
                defs: vec![],

                ..Default::default()
            });
            // A `?` in the condition early-returns: the then/else
            // edges leave the success continuation.
            if cond_try {
                self.try_split()
            } else {
                c
            }
        };
        if value_cond.is_none() {
            if let Some(n) = cond_node {
                self.panic_method_edges(n);
            }
        }
        // Branch guards only exist on the flat-expression path;
        // control-flow conditions have no single guard expression.
        let guard = if value_cond.is_none() {
            cond_node.and_then(|n| self.guard_expr(n))
        } else {
            None
        };

        let then_b = self.new_block();
        let join = self.new_block();
        let alt = node.child_by_field_name("alternative");
        let else_b = alt.map(|_| self.new_block());
        let false_target = else_b.unwrap_or(join);
        // X12 narrowing: `if let`/`let_chain` conditions pin the
        // scrutinee's variant inside the then-branch.
        if let Some(cond) = cond_node {
            for (var, variant) in condition_refinements(cond, self.source) {
                self.refine_variant(then_b, &var, variant);
            }
            // X12 narrowing (negative): `if let PAT = var .. else ..`
            // pins the complement variant on the else entry — sound
            // only for a lone `let_condition` with a payload-total
            // pattern on a two-variant enum (`Some(x)` fails ⟹ `None`;
            // `Some(5)` failing says nothing about `None` vs `Some(4)`).
            if let Some(e) = else_b {
                if let Some((var, variant)) = let_negative_refinement(cond, self.source) {
                    self.refine_variant(e, &var, variant);
                }
            }
        }
        match guard {
            Some(g) => {
                self.edge_guarded(src, then_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(src, false_target, &neg);
            }
            None => {
                self.edge(src, then_b);
                self.edge(src, false_target);
            }
        }

        // Then branch: `let` pattern bindings are visible inside it.
        self.current = Some(then_b);
        self.pending_result = result.clone();
        if !pat_defs.is_empty() {
            self.emit(Statement {
                uses: vec![],
                defs: pat_defs,

                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
        if let Some(cons) = node.child_by_field_name("consequence") {
            self.gen_seq(cons);
        }
        let then_exit = self.current.take();
        if let Some(t) = then_exit {
            self.edge(t, join);
        }

        // Else branch: a block, or an `else if` (nested if_expression).
        if let (Some(alt), Some(e)) = (alt, else_b) {
            self.current = Some(e);
            self.pending_result = result.clone();
            if let Some(inner) = first_named_child(alt) {
                match inner.kind() {
                    "block" => self.gen_seq(inner),
                    "if_expression" => self.gen_if(inner),
                    _ => {
                        let uses = self.uses_of(inner);
                        let expr_uses = self.expr_uses_of(inner);
                        self.emit(Statement {
                            uses,
                            expr_uses,
                            defs: vec![],

                            ..Default::default()
                        });
                    }
                }
            }
            let else_exit = self.current.take();
            if let Some(x) = else_exit {
                self.edge(x, join);
            }
        }

        self.pending_result = None;
        self.current = Some(join);
    }

    /// `while` / `while let`.
    fn gen_while(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };
        // `while` yields `()`: a pending result binding has no leaf
        // here, so drop it and let the join emit the fallback.
        self.pending_result = None;

        // The condition gets its own block: the back edge must
        // re-evaluate only the condition, not preceding statements.
        let cond_b = self.new_block();
        self.edge(c, cond_b);
        self.current = Some(cond_b);

        let (cond_uses, cond_expr_uses, pat_defs, cond_try) = self.condition_parts(node);

        // A control-flow condition lowers to real branches; the
        // body/exit edges leave its join.
        let cond_node = node.child_by_field_name("condition");
        let value_cond = cond_node.and_then(value_expr);
        let src = if let Some(v) = value_cond {
            self.gen_expr(v);
            match self.current {
                Some(j) => j,
                None => return,
            }
        } else {
            self.emit(Statement {
                uses: cond_uses,
                expr_uses: cond_expr_uses,
                defs: vec![],

                ..Default::default()
            });
            // A `?` in the condition early-returns: body/exit edges
            // leave the success continuation. `continue` still
            // targets `cond_b`, which re-evaluates the condition
            // (and re-splits) each iteration.
            if cond_try {
                self.try_split()
            } else {
                cond_b
            }
        };
        if value_cond.is_none() {
            if let Some(n) = cond_node {
                self.panic_method_edges(n);
            }
        }
        let guard = if value_cond.is_none() {
            cond_node.and_then(|n| self.guard_expr(n))
        } else {
            None
        };

        let body_b = self.new_block();
        let exit = self.new_block();
        // X12 narrowing: `while let` conditions pin the scrutinee's
        // variant inside the loop body (re-checked each iteration).
        if let Some(cond) = cond_node {
            for (var, variant) in condition_refinements(cond, self.source) {
                self.refine_variant(body_b, &var, variant);
            }
        }
        match guard {
            Some(g) => {
                self.edge_guarded(src, body_b, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(src, exit, &neg);
            }
            None => {
                self.edge(src, body_b);
                self.edge(src, exit);
            }
        }

        self.current = Some(body_b);
        if !pat_defs.is_empty() {
            self.emit(Statement {
                uses: vec![],
                defs: pat_defs,

                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
        let ctx = LoopCtx {
            break_target: exit,
            continue_target: cond_b,
        };
        let label = self.register_loop_label(node, ctx);
        if let Some(body) = node.child_by_field_name("body") {
            self.loop_stack.push(ctx);
            self.gen_seq(body);
            self.loop_stack.pop();
        }
        self.unregister_loop_label(label);
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b); // back edge
        }
        // X10 while-style slice: `while i <cmp> end { ...; i = i + k }`
        // records induction bounds when the update is the region's
        // single definition positioned so no use can observe the
        // post-update value.
        if let Some(cond) = cond_node {
            if let Some(ind) = self.while_induction(cond, c, cond_b, body_b, exit) {
                self.inductions.push(ind);
            }
        }
        self.current = Some(exit);
    }

    /// X10 while-style slice: recognize `while var <cmp> end { ...;
    /// var = var + k }` (k a positive integer constant) and record
    /// the induction bounds. Mirrors the Go clause producer — only
    /// ascending `<`/`<=` conditions with the variable on the left
    /// qualify. The update must be the region's *single* definition
    /// of `var`, live in a block whose only successor is the
    /// condition header, with no later use of `var` in that block —
    /// otherwise a use could observe the post-increment value and
    /// the `[start, end)` refinement would be unsound. `start` is
    /// the last pre-header definition of `var` when its value
    /// summarizes to an expression (`None` leaves the lower bound
    /// open, e.g. for parameters).
    fn while_induction(
        &self,
        cond: Node,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
    ) -> Option<LoopInduction> {
        // `var <cmp> end` with the variable on either side — `end >
        // var` normalizes to `var < end` via `swap_cmp`. `<`/`<=`
        // ascend, `>`/`>=` descend. When both sides are variables,
        // try the left binding first, then the right (`n > i` updates
        // `i`, not `n`).
        let guard = self.guard_expr(cond)?;
        let Expr::Binary { op, lhs, rhs } = &guard else {
            return None;
        };
        let pos = pos_of(&cond);
        for (var_side, end_side, op) in [(&**lhs, &**rhs, *op), (&**rhs, &**lhs, swap_cmp(*op))] {
            let Expr::Var(var) = var_side else {
                continue;
            };
            let (inclusive, descending) = match op {
                BinOp::Lt => (false, false),
                BinOp::Le => (true, false),
                BinOp::Gt => (false, true),
                BinOp::Ge => (true, true),
                _ => continue,
            };
            if let Some(ind) = self.while_induction_for(
                var.clone(),
                end_side.clone(),
                inclusive,
                descending,
                pre,
                header,
                body,
                exit,
                pos,
            ) {
                return Some(ind);
            }
        }
        None
    }

    /// The region/def/update checks shared by every `while`-induction
    /// candidate: exactly one in-region def of `var`, a constant
    /// step toward `end`, no post-update uses, and a summarized
    /// pre-header start.
    #[allow(clippy::too_many_arguments)]
    fn while_induction_for(
        &self,
        var: String,
        end: Expr,
        inclusive: bool,
        descending: bool,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
        pos: SourcePos,
    ) -> Option<LoopInduction> {
        // Loop region: descendants of `body` that can reach `header`
        // — the condition block doubles as latch (`continue` and the
        // back edge both target it), so `bwd(header)` covers every
        // loop-internal block while excluding the pre-header and
        // post-loop code.
        let n = self.blocks.len();
        let mut fwd = vec![false; n];
        let mut stack = vec![body];
        while let Some(b) = stack.pop() {
            if b >= n || fwd[b] {
                continue;
            }
            fwd[b] = true;
            stack.extend(self.blocks[b].successors.iter().copied());
        }
        let mut preds = vec![Vec::new(); n];
        for (b, block) in self.blocks.iter().enumerate() {
            for &s in &block.successors {
                if s < n {
                    preds[s].push(b);
                }
            }
        }
        let mut bwd = vec![false; n];
        let mut stack = vec![header];
        while let Some(b) = stack.pop() {
            if b >= n || bwd[b] {
                continue;
            }
            bwd[b] = true;
            stack.extend(preds[b].iter().copied());
        }
        let in_region: Vec<bool> = (0..n).map(|i| fwd[i] && bwd[i]).collect();

        // Exactly one definition of `var` in the region — the
        // update. The consumer re-checks this count, but gathering
        // the def here lets us validate its shape and position.
        let mut defs = 0usize;
        let mut found = None;
        for (i, &r) in in_region.iter().enumerate() {
            if !r {
                continue;
            }
            for (si, stmt) in self.blocks[i].statements.iter().enumerate() {
                for d in &stmt.defs {
                    if d.variable == var {
                        defs += 1;
                        found = Some((i, si, d));
                    }
                }
            }
        }
        if defs != 1 {
            return None;
        }
        let (def_block, def_stmt, def) = found?;

        // The update must step `var` toward `end` by a positive
        // integer constant: `var = var + k` / `var = k + var` /
        // `var += k` ascending, `var = var - k` / `var -= k`
        // descending (`var = k - var` is not monotone and never
        // matches). Compound arithmetic lowers to the same
        // `x <op> e` value shape.
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        let var_side = |e: &Expr| matches!(e, Expr::Var(v) if *v == var);
        match &def.value {
            Some(DefValue::Expr(Expr::Binary { op, lhs, rhs })) => {
                let ok = if descending {
                    *op == BinOp::Sub && var_side(lhs) && pos_const(rhs)
                } else {
                    *op == BinOp::Add
                        && (var_side(lhs) && pos_const(rhs) || var_side(rhs) && pos_const(lhs))
                };
                if !ok {
                    return None;
                }
            }
            _ => return None,
        }

        // The update's block must exit only to the header — nothing
        // in-region executes after it within an iteration.
        let succ = &self.blocks[def_block].successors;
        if succ.is_empty() || !succ.iter().all(|&s| s == header) {
            return None;
        }
        // No use of `var` may follow the update in its own block (the
        // def statement's own RHS read is fine — it sees the old
        // value).
        for stmt in &self.blocks[def_block].statements[def_stmt + 1..] {
            if stmt.uses.iter().any(|u| u.variable == var)
                || stmt.expr_uses.iter().any(|u| expr_has_var(&u.expr, &var))
            {
                return None;
            }
        }

        // Start: the last definition of `var` in the pre-header
        // block, when its value summarizes to an expression. The
        // pre-header executes on every path into the loop, so its
        // last `var` def is the reaching definition.
        let mut start = None;
        'outer: for stmt in self.blocks[pre].statements.iter().rev() {
            for d in stmt.defs.iter().rev() {
                if d.variable == var {
                    start = match &d.value {
                        Some(DefValue::Const(c)) => Some(Expr::Const(c.clone())),
                        Some(DefValue::Expr(e)) => Some(e.clone()),
                        Some(DefValue::Var(v)) => Some(Expr::Var(v.clone())),
                        _ => None,
                    };
                    break 'outer;
                }
            }
        }

        Some(LoopInduction {
            var,
            start,
            end: Some(end),
            inclusive,
            descending,
            step: None,
            pos,
            region: Some(LoopRegion {
                header,
                body,
                latch: header,
                exit,
            }),
        })
    }

    /// `loop { ... }`.
    fn gen_loop(&mut self, node: Node) {
        let Some(c) = self.current else { return };
        // `loop` values come from `break` operands, which are
        // unmodeled: drop any pending result binding.
        self.pending_result = None;

        let body_b = self.new_block();
        let exit = self.new_block();
        self.edge(c, body_b);

        self.current = Some(body_b);
        let ctx = LoopCtx {
            break_target: exit,
            continue_target: body_b,
        };
        let label = self.register_loop_label(node, ctx);
        if let Some(body) = node.child_by_field_name("body") {
            self.loop_stack.push(ctx);
            self.gen_seq(body);
            self.loop_stack.pop();
        }
        self.unregister_loop_label(label);
        if let Some(t) = self.current.take() {
            self.edge(t, body_b); // back edge
        }
        self.current = Some(exit);
    }

    /// `for pattern in iter { body }`, desugared to a header block
    /// (iterator uses), a body block (pattern defs first), and a
    /// back-edge block.
    fn gen_for(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };
        // `for` yields `()`: drop any pending result binding.
        self.pending_result = None;

        let iter = node.child_by_field_name("value");
        let iter_struct = iter.and_then(value_expr);
        let pat = node.child_by_field_name("pattern");
        let pat_defs = pat.map(|p| self.pattern_defs(p)).unwrap_or_default();
        let pat_uses = pat.map(|p| self.pattern_uses_of(p)).unwrap_or_default();

        // X10 first slice: `for i in <range>` with an identifier
        // pattern records the canonical induction bounds for a
        // future interval/trip-count consumer. Non-range iterables
        // and non-identifier patterns record nothing. The region
        // block ids are stamped once the loop's blocks exist (the
        // consumer slice needs them to scope per-use refinement).
        let mut induction = None;
        if let (Some(range), Some(pat_node)) = (iter, pat) {
            if range.kind() == "range_expression" && pat_node.kind() == "identifier" {
                let mut start = None;
                let mut end = None;
                let mut seen_op = false;
                // `inclusive` comes from the operator token's kind —
                // a substring search over the range text would also
                // match `..=`/`...` nested inside a bound expression.
                let mut inclusive = false;
                for child in range.children(&mut range.walk()) {
                    if matches!(child.kind(), ".." | "..=" | "...") {
                        seen_op = true;
                        inclusive = child.kind() != "..";
                        continue;
                    }
                    if !child.is_named() {
                        continue;
                    }
                    let e = expr_summary(child, self.source);
                    if seen_op {
                        end = e;
                    } else {
                        start = e;
                    }
                }
                induction = Some((
                    node_text(&pat_node, self.source).to_string(),
                    start,
                    end,
                    inclusive,
                ));
            }
        }

        let header = self.new_block();
        self.edge(c, header);

        // Header: the iterator expression (evaluated once). A
        // control-flow iterable lowers to real branches whose join is
        // the loop-entry point; a `?` early-returns before the loop,
        // so the body/exit edges leave the success continuation.
        self.current = Some(header);
        let src = if let Some(v) = iter_struct {
            self.gen_expr(v);
            match self.current {
                Some(j) => j,
                None => return,
            }
        } else {
            let iter_uses = iter.map(|v| self.uses_of(v)).unwrap_or_default();
            let iter_expr_uses = iter.map(|v| self.expr_uses_of(v)).unwrap_or_default();
            self.emit(Statement {
                uses: iter_uses,
                expr_uses: iter_expr_uses,
                defs: vec![],

                ..Default::default()
            });
            let s = if iter.is_some_and(contains_try) {
                self.try_split()
            } else {
                header
            };
            if let Some(it) = iter {
                self.panic_method_edges(it);
            }
            s
        };

        let body_b = self.new_block();
        let next_b = self.new_block();
        let exit = self.new_block();
        self.edge(src, body_b);
        self.edge(src, exit); // zero iterations

        // Body: pattern bindings first.
        self.current = Some(body_b);
        if !pat_defs.is_empty() || !pat_uses.is_empty() {
            self.emit(Statement {
                uses: pat_uses,
                defs: pat_defs,

                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
        let ctx = LoopCtx {
            break_target: exit,
            continue_target: next_b,
        };
        let label = self.register_loop_label(node, ctx);
        if let Some(body) = node.child_by_field_name("body") {
            self.loop_stack.push(ctx);
            self.gen_seq(body);
            self.loop_stack.pop();
        }
        self.unregister_loop_label(label);
        if let Some(t) = self.current.take() {
            self.edge(t, next_b);
        }
        self.edge(next_b, body_b);
        // The iterator may be exhausted after any iteration: the latch
        // also reaches the exit, so defs inside the body flow to
        // post-loop code.
        self.edge(next_b, exit);
        self.current = Some(exit);
        if let Some((var, start, end, inclusive)) = induction {
            self.inductions.push(LoopInduction {
                var,
                start,
                end,
                inclusive,
                descending: false,
                step: Some(1),
                pos: pos_of(&node),
                region: Some(LoopRegion {
                    header: src,
                    body: body_b,
                    latch: next_b,
                    exit,
                }),
            });
        }
    }

    /// `match scrutinee { arms }`.
    fn gen_match(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        // A pending result binding belongs to the arm values, not
        // the scrutinee or patterns/guards.
        let result = self.pending_result.take();
        let scrut = node.child_by_field_name("value");

        // A control-flow scrutinee lowers to real branches whose join
        // feeds the arms; `?` inside is modeled per statement.
        let src = if let Some(v) = scrut.and_then(value_expr) {
            self.gen_expr(v);
            match self.current {
                Some(j) => j,
                None => return,
            }
        } else {
            let scrut_uses = scrut.map(|v| self.uses_of(v)).unwrap_or_default();
            let scrut_expr_uses = scrut.map(|v| self.expr_uses_of(v)).unwrap_or_default();
            self.emit(Statement {
                uses: scrut_uses,
                expr_uses: scrut_expr_uses,
                defs: vec![],

                ..Default::default()
            });
            // A `?` in the scrutinee early-returns: arm edges leave
            // the success continuation.
            let s = if scrut.is_some_and(contains_try) {
                self.try_split()
            } else {
                c
            };
            if let Some(sc) = scrut {
                self.panic_method_edges(sc);
            }
            s
        };

        // X12 narrowing: a plain-identifier scrutinee lets arm
        // patterns pin its variant inside each arm's entry block.
        let scrut_var = scrut.and_then(|s| scrutinee_var(s, self.source));

        // Precompute per-arm pattern info for X12 narrowing.
        let arms: Vec<MatchArm> = node
            .child_by_field_name("body")
            .map(|body| {
                body.named_children(&mut body.walk())
                    .filter(|a| a.kind() == "match_arm")
                    .map(|arm| MatchArm::new(arm, self.source))
                    .collect()
            })
            .unwrap_or_default();

        let join = self.new_block();
        for (i, arm_info) in arms.iter().enumerate() {
            let arm = arm_info.node;
            let arm_b = self.new_block();
            self.edge(src, arm_b);

            self.current = Some(arm_b);
            if let Some(p) = arm_info.pat {
                if let Some(var) = &scrut_var {
                    if let Some(variant) = &arm_info.pinned {
                        self.refine_variant(arm_b, var, variant.clone());
                    } else if arm_info.catch_all {
                        // X12 negative narrowing: a catch-all arm is
                        // reached only when every preceding arm
                        // failed. When exactly one variant is excluded
                        // by a preceding unguarded payload-total pin,
                        // the scrutinee must be the complement.
                        if let Some(variant) = match_catch_all_refinement(&arms[..i]) {
                            self.refine_variant(arm_b, var, variant);
                        }
                    }
                }
                let defs = self.pattern_defs(p);
                let uses = self.pattern_uses_of(p);
                if !defs.is_empty() || !uses.is_empty() {
                    self.emit(Statement {
                        uses,
                        defs,
                        ..Default::default()
                    });
                }
            }
            if let Some(guard) = arm_info.guard {
                self.gen_guard(guard);
            }
            if let Some(val) = arm.child_by_field_name("value") {
                self.pending_result = result.clone();
                self.gen_expr(val);
                self.pending_result = None;
            }
            let arm_exit = self.current.take();
            if let Some(x) = arm_exit {
                self.edge(x, join);
            }
        }
        self.pending_result = None;
        self.current = Some(join);
    }

    /// A match-arm guard (`match_pattern`'s `condition` field). A
    /// control-flow guard (`pat if if ..`, `pat if match ..`) lowers
    /// to real branches so bindings inside its arms are modeled
    /// before the arm body. `let` guards (`let_condition`, and
    /// `let_chain` for `&&`-chained let guards) bind their pattern
    /// names and use their value expressions; everything else is a
    /// flat use.
    fn gen_guard(&mut self, guard: Node) {
        match guard.kind() {
            "let_condition" => self.gen_let_condition(guard),
            "let_chain" => {
                let mut cur = guard.walk();
                for c in guard.named_children(&mut cur) {
                    match c.kind() {
                        "let_condition" => self.gen_let_condition(c),
                        _ => {
                            if let Some(g) = value_expr(c) {
                                self.gen_expr(g);
                            } else {
                                let uses = self.uses_of(c);
                                let expr_uses = self.expr_uses_of(c);
                                self.emit_with_try(uses, expr_uses, vec![], contains_try(c));
                            }
                        }
                    }
                }
            }
            _ => {
                if let Some(g) = value_expr(guard) {
                    self.gen_expr(g);
                } else {
                    let uses = self.uses_of(guard);
                    let expr_uses = self.expr_uses_of(guard);
                    self.emit_with_try(uses, expr_uses, vec![], contains_try(guard));
                }
            }
        }
    }

    /// `let Pat = expr` inside a guard position: emit pattern defs,
    /// then the value expression's uses (a control-flow value lowers
    /// to real branches).
    fn gen_let_condition(&mut self, node: Node) {
        if let Some(pat) = node.child_by_field_name("pattern") {
            let defs = self.pattern_defs(pat);
            let uses = self.pattern_uses_of(pat);
            if !defs.is_empty() || !uses.is_empty() {
                self.emit(Statement {
                    uses,
                    defs,
                    ..Default::default()
                });
            }
        }
        if let Some(val) = node.child_by_field_name("value") {
            if let Some(g) = value_expr(val) {
                self.gen_expr(g);
            } else {
                let uses = self.uses_of(val);
                let expr_uses = self.expr_uses_of(val);
                self.emit_with_try(uses, expr_uses, vec![], contains_try(val));
            }
        }
    }

    /// `return [expr]`: a control-flow operand (`return if ..`,
    /// `return match ..`) lowers to real branches so definitions
    /// inside its arms are modeled before the path dies. A `?` in
    /// the operand splits first: the early-return edge reaches the
    /// shared exit block while the success continuation dies with the
    /// return.
    fn gen_return(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let operand = first_named_child(node);
        // Record the return marker before lowering the operand: the
        // operand contributes uses only, so its expression evaluates
        // against the pre-operand environment.
        let rv = ReturnValue {
            expr: operand.and_then(|o| expr_summary(o, self.source)),
            // No operand is a unit exit (`return`/`return;`); an
            // unsummarizable operand stays a value exit.
            unit: operand.is_none(),
            pos: pos_of(&node),
        };
        self.emit(Statement {
            returns: vec![rv],
            ..Default::default()
        });
        if let Some(op) = operand.and_then(value_expr) {
            self.gen_expr(op);
        } else {
            let uses = self.uses_of(node);
            let expr_uses = self.expr_uses_of(node);
            self.emit_with_try(uses, expr_uses, vec![], contains_try(node));
            self.panic_method_edges(node);
        }
        self.current = None;
    }

    /// `break [value]` / `continue`: edge to the jump target, then
    /// the fallthrough path dies. A `'a` label resolves through
    /// [`Self::label_targets`] to the enclosing labeled loop's
    /// exit/continue block; labels on non-loop constructs and
    /// unknown labels (invalid Rust) fall back to the nearest
    /// enclosing loop. A control-flow operand lowers to real
    /// branches before the jump kills the path.
    fn gen_jump(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = node.walk();
        let operands: Vec<Node> = node
            .named_children(&mut cursor)
            .filter(|c| c.kind() != "label")
            .collect();
        let structured = if operands.len() == 1 {
            value_expr(operands[0])
        } else {
            None
        };
        match structured {
            Some(v) => self.gen_expr(v),
            None => {
                // A `?` in the operand early-returns from the
                // function: the split sends that path to the shared
                // exit block, and only the success continuation edges
                // to the break/continue target.
                let uses = self.uses_of(node);
                let expr_uses = self.expr_uses_of(node);
                self.emit_with_try(uses, expr_uses, vec![], contains_try(node));
            }
        }
        if let Some(c) = self.current {
            let is_break = node.kind() == "break_expression";
            let labeled = label_name(node, self.source).and_then(|n| {
                self.label_targets.get(&n).map(|t| {
                    if is_break {
                        t.break_target
                    } else {
                        t.continue_target
                    }
                })
            });
            let target = labeled.or_else(|| {
                self.loop_stack.last().map(|l| {
                    if is_break {
                        l.break_target
                    } else {
                        l.continue_target
                    }
                })
            });
            if let Some(t) = target {
                self.edge(c, t);
            }
        }
        self.current = None;
    }

    /// Uses, pattern definitions, expression uses, and `?`-presence
    /// of an `if`/`while` condition, handling `let_condition`
    /// (`if let`/`while let`).
    fn condition_parts(
        &mut self,
        node: Node,
    ) -> (Vec<VariableUse>, Vec<ExprUse>, Vec<Definition>, bool) {
        let Some(cond) = node.child_by_field_name("condition") else {
            return (vec![], vec![], vec![], false);
        };
        let has_try = contains_try(cond);
        if cond.kind() == "let_condition" {
            let value = cond.child_by_field_name("value");
            let mut uses = value.map(|v| self.uses_of(v)).unwrap_or_default();
            let expr_uses = value.map(|v| self.expr_uses_of(v)).unwrap_or_default();
            let pat = cond.child_by_field_name("pattern");
            let defs = pat.map(|p| self.pattern_defs(p)).unwrap_or_default();
            if let Some(p) = pat {
                uses.extend(self.pattern_uses_of(p));
            }
            (uses, expr_uses, defs, has_try)
        } else if cond.kind() == "let_chain" {
            // `if let A = x && let B = y` (let-chains): each
            // `let_condition` contributes pattern defs and value
            // uses; plain expressions contribute uses.
            let mut uses = Vec::new();
            let mut expr_uses = Vec::new();
            let mut defs = Vec::new();
            let mut cursor = cond.walk();
            for c in cond.named_children(&mut cursor) {
                if c.kind() == "let_condition" {
                    if let Some(v) = c.child_by_field_name("value") {
                        uses.extend(self.uses_of(v));
                        expr_uses.extend(self.expr_uses_of(v));
                    }
                    if let Some(p) = c.child_by_field_name("pattern") {
                        defs.extend(self.pattern_defs(p));
                        uses.extend(self.pattern_uses_of(p));
                    }
                } else {
                    uses.extend(self.uses_of(c));
                    expr_uses.extend(self.expr_uses_of(c));
                }
            }
            (uses, expr_uses, defs, has_try)
        } else {
            (self.uses_of(cond), self.expr_uses_of(cond), vec![], has_try)
        }
    }

    /// Extract binding definitions from a pattern node.
    fn pattern_defs(&mut self, pattern: Node) -> Vec<Definition> {
        let mut bindings = Vec::new();
        collect_pattern_bindings(pattern, self.source, &mut bindings);
        bindings
            .into_iter()
            .map(|(name, pos)| self.def(&name, pos))
            .collect()
    }

    /// Uses contributed by a pattern: path heads (`Fact` in
    /// `Fact::CallEdge`) and constructor names (`Foo` in `Foo { .. }`
    /// or `Foo(..)`) read the type/variant namespace; bare bindings
    /// do not count as uses.
    fn pattern_uses_of(&self, pattern: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_pattern_uses(pattern, self.source, &mut out, false);
        out
    }

    fn uses_of(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, &mut out);
        collect_calls(node, self.source, &mut self.pending_calls);
        out
    }

    /// Compound expressions read inside an expression subtree — the
    /// [`ExprUse`] counterpart of [`Self::uses_of`].
    fn expr_uses_of(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        collect_expr_uses(node, self.source, &mut out);
        out
    }
}

/// Label name on a loop or jump node (`'a:` / `break 'a`), without
/// the leading quote. `None` when unlabeled.
fn label_name(node: Node, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let label = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "label")?;
    let mut lc = label.walk();
    let ident = label
        .named_children(&mut lc)
        .find(|c| c.kind() == "identifier");
    let text = ident
        .map(|i| node_text(&i, source).to_string())
        .unwrap_or_else(|| node_text(&label, source).to_string());
    Some(text.trim_start_matches('\'').to_string())
}

/// Whether `node`'s subtree contains a `?` operator
/// (`try_expression`). Inside macro token trees the `?` is an
/// unparsed anonymous token (kind `"?"`), which is also detected —
/// `foo!(bar()?)` applies `?` to the enclosing function once the
/// macro expands. Subtrees that lower to separate graphs
/// (closures, async blocks, nested items) are not descended into:
/// their `?` returns from their own function, not this one.
/// Attribute token trees are skipped: `?` there is attribute
/// syntax, not the try operator.
fn contains_try(node: Node) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    match node.kind() {
        "try_expression" | "?" => return true,
        "closure_expression"
        | "async_block"
        | "label"
        | "function_item"
        | "struct_item"
        | "enum_item"
        | "union_item"
        | "trait_item"
        | "impl_item"
        | "mod_item"
        | "use_declaration"
        | "const_item"
        | "static_item"
        | "type_item"
        | "macro_definition"
        | "attribute_item"
        | "inner_attribute_item" => return false,
        _ => {}
    }
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(contains_try);
    found
}

fn first_named_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    let first = node.named_children(&mut cursor).next();
    first
}

/// Control-flow/block expressions that get real CFG structure in
/// value position: `if`/`match`/`for`/`while`/`loop` and `block`,
/// looking through `parenthesized_expression` wrappers. Returns the
/// unwrapped node to lower; `None` for everything else (which stays
/// a flat uses statement).
fn value_expr(node: Node) -> Option<Node> {
    let mut n = node;
    while n.kind() == "parenthesized_expression" {
        n = first_named_child(n)?;
    }
    matches!(
        n.kind(),
        "if_expression"
            | "match_expression"
            | "for_expression"
            | "while_expression"
            | "loop_expression"
            | "block"
    )
    .then_some(n)
}

/// Names bound by a `use` declaration's argument tree: leaf
/// identifiers, `as` aliases, and `self` items (which bind the
/// enclosing path's last segment). Wildcards (`*`), `crate`/`self`/
/// `super` path keywords, and `super` final segments bind nothing.
fn use_bound_names(node: Node, source: &str, out: &mut Vec<(String, SourcePos)>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "use_as_clause" => {
            if let Some(alias) = node.child_by_field_name("alias") {
                out.push((node_text(&alias, source).to_string(), pos_of(&alias)));
            }
        }
        "use_wildcard" | "crate" | "self" | "super" | "metavariable" => {}
        "use_list" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                use_bound_names(child, source, out);
            }
        }
        "scoped_use_list" => {
            // `path::{items}`: a `self` item binds the path's last
            // segment (`use a::b::{self}` binds `b`).
            let self_name = node
                .child_by_field_name("path")
                .and_then(|p| path_last_segment(p, source));
            if let Some(list) = node.child_by_field_name("list") {
                let mut cursor = list.walk();
                for child in list.named_children(&mut cursor) {
                    if child.kind() == "self" {
                        if let Some(name) = &self_name {
                            out.push((name.clone(), pos_of(&child)));
                        }
                    } else {
                        use_bound_names(child, source, out);
                    }
                }
            }
        }
        "scoped_identifier" => {
            if let Some(name) = node.child_by_field_name("name") {
                if name.kind() == "identifier" {
                    out.push((node_text(&name, source).to_string(), pos_of(&name)));
                }
            }
        }
        "identifier" => {
            out.push((node_text(&node, source).to_string(), pos_of(&node)));
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                use_bound_names(child, source, out);
            }
        }
    }
}

/// Last segment name of a use path (`a::b::c` -> `c`, `a` -> `a`);
/// `None` for `crate`/`self`/`super` roots.
fn path_last_segment(node: Node, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(&node, source).to_string()),
        "scoped_identifier" => node
            .child_by_field_name("name")
            .filter(|n| n.kind() == "identifier")
            .map(|n| node_text(&n, source).to_string()),
        _ => None,
    }
}

fn is_item_or_comment(kind: &str) -> bool {
    kind.contains("comment")
        || matches!(
            kind,
            "function_item"
                | "struct_item"
                | "enum_item"
                | "union_item"
                | "trait_item"
                | "impl_item"
                | "mod_item"
                | "use_declaration"
                | "const_item"
                | "static_item"
                | "type_item"
                | "macro_definition"
                | "extern_crate_declaration"
                | "empty_statement"
        )
}

/// Collect variable-use positions from an expression subtree.
///
/// Counts `identifier`, `self`, `shorthand_field_identifier`, and
/// `type_identifier` nodes (type positions and struct-literal names
/// count as uses for import tracking), excluding non-head path
/// segments (`b` in `a::b`), field names, and macro names; path heads
/// count as uses. Closure/async
/// interiors are not traversed; instead their free variables are emitted
/// as capture uses via [`closure_capture_uses`]. Nested items remain
/// skipped.
fn collect_uses(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" | "self" | "shorthand_field_identifier" | "type_identifier" => {
            if is_variable_use(&node, source) {
                out.push(VariableUse {
                    variable: node_text(&node, source).to_string(),
                    pos: pos_of(&node),
                });
            }
            return;
        }
        "closure_expression" | "async_block" => {
            out.extend(closure_capture_uses(node, source));
            return;
        }
        // Pattern-bearing statements reachable inside flattened
        // expression subtrees (a `match`/`if` nested in a call
        // argument whose arms contain blocks): their `pattern`
        // fields bind names — only constructor/path uses count,
        // never the bindings themselves.
        "let_declaration" | "for_expression" | "let_condition" => {
            collect_uses_with_patterns(node, source, out);
            return;
        }
        "match_arm" => {
            collect_uses_match_arm(node, source, out);
            return;
        }
        "call_expression" => {
            // `recv.m(..)` / `Type::m(..)` may resolve to a trait
            // method/assoc-fn provided by an in-scope `use` import;
            // record uses for matching well-known trait names (see
            // [`TRAIT_ITEMS`]).
            push_trait_uses(node, source, out);
        }
        "token_tree" => {
            // Inside macro token trees calls are flat token sequences
            // (`ident . ident ( .. )`), not `call_expression` nodes;
            // scan for the same `recv.m(..)` shape so trait uses are
            // still recorded (`format!("{:x}", h.finish())`).
            push_trait_uses_in_token_tree(node, source, out);
        }
        "label" | "function_item" | "struct_item" | "enum_item" | "union_item" | "trait_item"
        | "impl_item" | "mod_item" | "use_declaration" | "const_item" | "static_item"
        | "type_item" | "macro_definition" => return,
        "string_literal" | "raw_string_literal" => {
            if in_format_macro(&node, source) {
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    if child.kind() == "string_content" {
                        collect_format_captures(child, source, out);
                    }
                }
            }
            return;
        }
        k if k.contains("comment") => return,
        _ if token_tree_keyword_use(&node, source) => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_uses(child, source, out);
    }
}

/// Well-known trait names (as bound by a bare `use` leaf) mapped to
/// method/associated-function names they provide. Rust method calls
/// (`recv.m()`, `Type::m()`) resolve through any in-scope trait, so
/// the lowering cannot tell which import supplied `m` without type
/// information; this table records a use of each matching trait name
/// as a documented over-approximation (a genuinely unused import of a
/// trait with a colliding item name is masked). Inherent methods with
/// the same names also produce these uses. Covers common `std`/`core`
/// traits plus frequently used extension traits; renamed (`as`)
/// imports and glob imports are not matched.
const TRAIT_ITEMS: &[(&str, &[&str])] = &[
    (
        "Read",
        &[
            "read",
            "read_to_end",
            "read_to_string",
            "read_exact",
            "bytes",
            "chain",
            "take",
        ],
    ),
    ("Write", &["write", "write_all", "write_fmt", "flush"]),
    ("Seek", &["seek", "rewind", "stream_position"]),
    (
        "BufRead",
        &[
            "fill_buf",
            "consume",
            "lines",
            "read_line",
            "read_until",
            "split",
        ],
    ),
    ("Hash", &["hash"]),
    ("Hasher", &["finish", "write"]),
    (
        "Iterator",
        &[
            "next",
            "map",
            "filter",
            "fold",
            "collect",
            "enumerate",
            "zip",
            "any",
            "all",
            "find",
            "position",
        ],
    ),
    ("IntoIterator", &["into_iter"]),
    ("Extend", &["extend"]),
    ("FromIterator", &["from_iter"]),
    ("Future", &["poll"]),
    ("IsTerminal", &["is_terminal"]),
    ("PermissionsExt", &["from_mode", "mode", "uid", "gid"]),
    (
        "MetadataExt",
        &[
            "dev", "ino", "mode", "nlink", "uid", "gid", "rdev", "blksize", "blocks", "atime",
            "mtime", "ctime", "atim", "mtim", "ctim",
        ],
    ),
    (
        "CommandExt",
        &[
            "arg",
            "args",
            "env",
            "envs",
            "env_clear",
            "env_remove",
            "current_dir",
            "stdin",
            "stdout",
            "stderr",
        ],
    ),
    ("Error", &["source"]),
    ("ToString", &["to_string"]),
    ("AsRef", &["as_ref"]),
];

/// Record uses for well-known traits that may provide the called
/// method/associated function (`recv.m(..)` field callees and
/// `Path::m(..)` scoped callees). See [`TRAIT_ITEMS`].
fn push_trait_uses(call: Node, source: &str, out: &mut Vec<VariableUse>) {
    let Some(func) = call.child_by_field_name("function") else {
        return;
    };
    let name_node = match func.kind() {
        "field_expression" => func.child_by_field_name("field"),
        "scoped_identifier" => func
            .named_children(&mut func.walk())
            .filter(|c| c.kind() == "identifier")
            .last(),
        _ => None,
    };
    let Some(name_node) = name_node else { return };
    let method = node_text(&name_node, source);
    for (trait_name, items) in TRAIT_ITEMS {
        if items.contains(&method) {
            out.push(VariableUse {
                variable: (*trait_name).to_string(),
                pos: pos_of(&name_node),
            });
        }
    }
}

/// Scan a macro `token_tree` for `recv.method(..)` shapes. Token-tree
/// contents are flat tokens — `h.finish()` appears as
/// `identifier . identifier token_tree` — so [`push_trait_uses`]'s
/// `call_expression` matching cannot see them. Records trait uses
/// for `IDENT . IDENT` immediately followed by a `(...)` group.
fn push_trait_uses_in_token_tree(tt: Node, source: &str, out: &mut Vec<VariableUse>) {
    let children: Vec<Node> = tt.children(&mut tt.walk()).collect();
    for w in children.windows(4) {
        if w[0].kind() == "identifier"
            && w[1].kind() == "."
            && w[2].kind() == "identifier"
            && w[3].kind() == "token_tree"
            && node_text(&w[3], source).starts_with('(')
        {
            let method = node_text(&w[2], source);
            for (trait_name, items) in TRAIT_ITEMS {
                if items.contains(&method) {
                    out.push(VariableUse {
                        variable: (*trait_name).to_string(),
                        pos: pos_of(&w[2]),
                    });
                }
            }
        }
    }
}

/// Whether an anonymous token inside a macro `token_tree` spells a
/// valid identifier. Tree-sitter emits edition keywords (`gen`,
/// `async`, `await`, `union`, ...) as anonymous tokens there even
/// though pre-reservation editions allow them as variable names, so
/// `let gen = ...; assert!(gen(..))` would otherwise lose the use.
/// Path heads/non-heads and macro names (`foo!`) follow the same
/// rules as [`is_variable_use`].
fn token_tree_keyword_use(node: &Node, source: &str) -> bool {
    if node.is_named() {
        return false;
    }
    let mut in_tt = false;
    let mut cur = node.parent();
    while let Some(n) = cur {
        match n.kind() {
            "token_tree" => {
                in_tt = true;
                break;
            }
            "macro_invocation" | "source_file" => break,
            _ => cur = n.parent(),
        }
    }
    if !in_tt {
        return false;
    }
    let text = node_text(node, source);
    let bytes = text.as_bytes();
    if bytes.is_empty() || !is_ident_start(bytes[0]) || !bytes.iter().all(|b| is_ident_continue(*b))
    {
        return false;
    }
    if matches!(text, "crate" | "super" | "Self" | "_") {
        return false;
    }
    if let Some(prev) = node.prev_sibling() {
        if node_text(&prev, source) == "::" {
            return false;
        }
    }
    if let Some(next) = node.next_sibling() {
        let t = node_text(&next, source);
        if t == "!" || (t == "::" && text == "self") {
            return false;
        }
    }
    true
}

/// Collect compound-expression uses from an expression subtree.
/// Every `binary_expression`/`unary_expression` node that
/// [`rhs_value`] summarizes to a [`DefValue::Expr`] tree is recorded
/// at its own position; children are still visited so nested
/// subexpressions (`a + (b * c)`) each get their own use. Traversal
/// scope rules mirror [`collect_uses`]: deferred-execution contexts
/// (closures, async blocks, nested items) and labels are skipped.
fn collect_expr_uses(node: Node, source: &str, out: &mut Vec<ExprUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "binary_expression" | "unary_expression" => {
            if let Some(DefValue::Expr(e @ (Expr::Unary { .. } | Expr::Binary { .. }))) =
                rhs_value(node, source)
            {
                out.push(ExprUse {
                    expr: e,
                    pos: pos_of(&node),
                });
            }
        }
        "closure_expression" | "async_block" | "label" | "function_item" | "struct_item"
        | "enum_item" | "union_item" | "trait_item" | "impl_item" | "mod_item"
        | "use_declaration" | "const_item" | "static_item" | "type_item" | "macro_definition" => {
            return
        }
        k if k.contains("comment") => return,
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_expr_uses(child, source, out);
    }
}

/// Macros whose string arguments are format strings. Captures in
/// string literals inside these macros' token trees count as uses;
/// other macros' strings are ignored.
const FORMAT_MACROS: &[&str] = &[
    "format",
    "format_args",
    "format_args_nl",
    "print",
    "println",
    "eprint",
    "eprintln",
    "write",
    "writeln",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "unreachable",
    "todo",
    "unimplemented",
];

/// Whether a string literal sits inside the token tree of a standard
/// format macro (`println!("{x}")`, `format_args!(...)`, ...).
fn in_format_macro(node: &Node, source: &str) -> bool {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == "macro_invocation" {
            return n
                .child_by_field_name("macro")
                .map(|m| {
                    let text = node_text(&m, source);
                    let name = text.rsplit("::").next().unwrap_or(text);
                    FORMAT_MACROS.contains(&name)
                })
                .unwrap_or(false);
        }
        cur = n.parent();
    }
    false
}

/// `true` when `node` is a `macro_invocation` of an
/// unconditionally-diverging macro — `panic!`, `todo!`,
/// `unimplemented!`, `unreachable!` — matched on the macro name's
/// last `::` segment (same spelling-based policy as variant
/// lowering; a user macro named `panic` is a documented false
/// positive that kills a live path). `assert!`-family macros panic
/// only conditionally and return `false`.
fn diverging_macro(node: Node, source: &str) -> bool {
    if node.kind() != "macro_invocation" {
        return false;
    }
    let Some(mac) = node.child_by_field_name("macro") else {
        return false;
    };
    let text = node_text(&mac, source);
    let name = text.rsplit("::").next().unwrap_or(text);
    matches!(name, "panic" | "todo" | "unimplemented" | "unreachable")
}

/// `assert!`/`assert_eq!`/`assert_ne!` and `debug_assert!`-family
/// macros panic only when their condition fails — may-panic producers
/// (X9) recorded as `error_edges` by [`Builder::panic_macro_edge`];
/// unlike [`diverging_macro`] they do not kill the path.
fn panic_macro(node: Node, source: &str) -> bool {
    if node.kind() != "macro_invocation" {
        return false;
    }
    let Some(mac) = node.child_by_field_name("macro") else {
        return false;
    };
    let text = node_text(&mac, source);
    let name = text.rsplit("::").next().unwrap_or(text);
    matches!(
        name,
        "assert"
            | "assert_eq"
            | "assert_ne"
            | "debug_assert"
            | "debug_assert_eq"
            | "debug_assert_ne"
    )
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Row/column of a byte offset within `bytes`, whose first byte sits
/// at `start` (tree-sitter columns are byte offsets).
fn offset_pos(bytes: &[u8], offset: usize, start: tree_sitter::Point) -> SourcePos {
    let mut row = start.row;
    let mut col = start.column;
    for &b in &bytes[..offset.min(bytes.len())] {
        if b == b'\n' {
            row += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    SourcePos { row, col }
}

/// Record implicit argument captures in a format string
/// (`{name}`, `{:>width$}`, `{name:.*}` style precision refs) as uses.
/// `{{`/`}}` escapes, positional `{0}`/`{}` args, and format-type
/// specs are ignored.
fn collect_format_captures(content: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    let text = node_text(&content, source);
    let start = content.start_position();
    let bytes = text.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        match bytes[i] {
            b'{' if i + 1 < bytes.len() && bytes[i + 1] == b'{' => i += 2,
            b'}' if i + 1 < bytes.len() && bytes[i + 1] == b'}' => i += 2,
            b'{' => {
                // Find the matching close brace (depth-tracked so a
                // stray nested `{` does not end the scan early).
                let mut depth = 1usize;
                let mut j = i + 1;
                while j < bytes.len() && depth > 0 {
                    match bytes[j] {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    j += 1;
                }
                let closed = depth == 0;
                let body_end = if closed { j - 1 } else { bytes.len() };

                // Head argument: an identifier (`{name}`, `{name:...}`)
                // captures a variable; digits/empty are positional.
                let mut head_end = i + 1;
                if head_end < body_end && is_ident_start(bytes[head_end]) {
                    let s = head_end;
                    while head_end < body_end && is_ident_continue(bytes[head_end]) {
                        head_end += 1;
                    }
                    out.push(VariableUse {
                        variable: text[s..head_end].to_string(),
                        pos: offset_pos(bytes, s, start),
                    });
                }

                // Width/precision argument refs (`ident$`) in the
                // format spec also capture variables.
                let mut m = head_end;
                while m < body_end {
                    if is_ident_start(bytes[m]) {
                        let s = m;
                        while m < body_end && is_ident_continue(bytes[m]) {
                            m += 1;
                        }
                        if m < body_end && bytes[m] == b'$' {
                            out.push(VariableUse {
                                variable: text[s..m].to_string(),
                                pos: offset_pos(bytes, s, start),
                            });
                        }
                    } else {
                        m += 1;
                    }
                }

                i = if closed { j } else { bytes.len() };
            }
            _ => i += 1,
        }
    }
}

/// Whether an identifier-like node is a variable use (vs. a non-head
/// path segment, field name, macro name, or type position). Path heads
/// (`HashMap` in `HashMap::new`, `calls` in `calls::store`) count as
/// uses so `use` bindings and module/type heads are not reported
/// unused; `self`/`crate`/`super`/`Self` path roots stay excluded.
fn is_variable_use(node: &Node, source: &str) -> bool {
    let text = node_text(node, source);
    if matches!(text, "crate" | "super" | "Self" | "_") {
        return false;
    }
    // Non-head path segments (`b` in `a::b`) are preceded by `::`.
    if let Some(prev) = node.prev_sibling() {
        let t = node_text(&prev, source);
        if t == "::" {
            return false;
        }
        // Field/method names (`x.f`, `x.m()`) inside macro token
        // trees are flat tokens; outside them they parse as
        // `field_identifier` and never reach this check.
        if t == "." {
            return false;
        }
    }
    if let Some(next) = node.next_sibling() {
        let t = node_text(&next, source);
        if t == "::" {
            // `self::module` is a path root, not the receiver binding.
            return text != "self";
        }
        if t == "!" {
            return false;
        }
        // Inside macro token trees a `name:` identifier is a
        // struct-literal field name (or label), not a variable read.
        if t == ":" {
            return false;
        }
    }
    true
}

/// Collect binding names from a pattern subtree.
///
/// `identifier` and `shorthand_field_identifier` nodes are bindings,
/// except constructor positions: the first named child of
/// `tuple_struct_pattern`/`struct_pattern` (e.g. `Some` in
/// `Some(x)`), path/type subtrees, and uppercase-starting names that
/// are enum-variant/constant patterns rather than bindings (`None`,
/// `Foo::Bar`'s bare `Bar` form) are skipped.
fn collect_pattern_bindings(node: Node, source: &str, out: &mut Vec<(String, SourcePos)>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" | "shorthand_field_identifier" => {
            let text = node_text(&node, source);
            if !text.chars().next().is_some_and(char::is_uppercase) {
                out.push((text.to_string(), pos_of(&node)));
            }
            return;
        }
        "tuple_struct_pattern" | "struct_pattern" => {
            // First named child is the constructor/type; the rest are
            // sub-patterns.
            let mut cursor = node.walk();
            for (i, child) in node.named_children(&mut cursor).enumerate() {
                if i > 0 {
                    collect_pattern_bindings(child, source, out);
                }
            }
            return;
        }
        "scoped_identifier"
        | "scoped_type_identifier"
        | "type_identifier"
        | "primitive_type"
        | "generic_type"
        | "lifetime" => return,
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_pattern_bindings(child, source, out);
    }
}

/// [`collect_uses`] for nodes carrying a `pattern` field
/// (`let_declaration`, `for_expression`, `let_condition`): the
/// pattern subtree contributes only constructor/path uses via
/// [`collect_pattern_uses`]; every other field recurses normally.
fn collect_uses_with_patterns(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    let mut cursor = node.walk();
    for (i, child) in node.named_children(&mut cursor).enumerate() {
        if node.field_name_for_named_child(i as u32) == Some("pattern") {
            collect_pattern_uses(child, source, out, false);
        } else {
            collect_uses(child, source, out);
        }
    }
}

/// [`collect_uses`] for `match_arm` nodes inside flattened
/// expression subtrees: the `match_pattern` wrapper's pattern child
/// binds names (constructor/path uses only) while its `condition`
/// guard and the arm `value` recurse normally — the same split
/// `gen_match` applies.
fn collect_uses_match_arm(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if let Some(pat) = node.child_by_field_name("pattern") {
        if pat.kind() == "match_pattern" {
            let guard = pat.child_by_field_name("condition");
            let mut cur = pat.walk();
            for c in pat.named_children(&mut cur) {
                if Some(c.id()) == guard.map(|g| g.id()) {
                    collect_uses(c, source, out);
                } else {
                    collect_pattern_uses(c, source, out, false);
                }
            }
        } else {
            collect_pattern_uses(pat, source, out, false);
        }
    }
    if let Some(val) = node.child_by_field_name("value") {
        collect_uses(val, source, out);
    }
}

/// Collect uses from a pattern subtree. `ctor` marks the
/// constructor position of `tuple_struct_pattern`/`struct_pattern`
/// (first named child), where a bare `identifier`/`type_identifier`
/// names the variant/type rather than binding a variable.
fn collect_pattern_uses(node: Node, source: &str, out: &mut Vec<VariableUse>, ctor: bool) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "scoped_identifier" | "scoped_type_identifier" => {
            if let Some(head) = node.named_children(&mut node.walk()).next() {
                push_pattern_use(&head, source, out);
            }
            return;
        }
        "identifier" | "type_identifier" | "shorthand_field_identifier" if ctor => {
            push_pattern_use(&node, source, out);
            return;
        }
        "tuple_struct_pattern" | "struct_pattern" => {
            let mut cursor = node.walk();
            let mut children = node.named_children(&mut cursor);
            if let Some(first) = children.next() {
                collect_pattern_uses(first, source, out, true);
            }
            for child in children {
                collect_pattern_uses(child, source, out, false);
            }
            return;
        }
        _ => {}
    }

    for child in node.named_children(&mut node.walk()) {
        collect_pattern_uses(child, source, out, false);
    }
}

fn push_pattern_use(node: &Node, source: &str, out: &mut Vec<VariableUse>) {
    let text = node_text(node, source);
    if matches!(text, "_" | "self" | "Self" | "crate" | "super") {
        return;
    }
    out.push(VariableUse {
        variable: text.to_string(),
        pos: pos_of(node),
    });
}

/// The bound name of a simple `let` pattern, unwrapping `mut`/`ref`/
/// parenthesized wrappers. Returns `None` for destructuring and other
/// compound patterns.
fn simple_pattern_name(mut node: Node, source: &str) -> Option<String> {
    loop {
        match node.kind() {
            "identifier" => return Some(node_text(&node, source).to_string()),
            "mutable_pattern" | "ref_pattern" | "parenthesized_pattern" => {
                node = node.named_children(&mut node.walk()).next()?;
            }
            _ => return None,
        }
    }
}

/// `true` when `node` is exactly one call expression — the `x = f()`
/// shape. Parentheses unwrap; every other wrapper (`-f()`, `f()?`,
/// `f() as T`, `f().await`, field/method chains ending in a call are
/// still `call_expression` at the top) decides structurally. Feeds
/// [`Definition::rhs_is_call`] for the interprocedural
/// constant-propagation consumer (AUDIT-DF-006).
fn is_bare_call(node: Node) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    match node.kind() {
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .is_some_and(is_bare_call),
        "call_expression" => true,
        _ => false,
    }
}

/// Summarize an assignment/`let` right-hand side for constant
/// propagation: literals become [`DefValue::Const`], bare identifiers
/// become [`DefValue::Var`] copies, parenthesized expressions unwrap,
/// unary `-`/`+` on integer literals negates, and enum variant
/// constructors (`None`, `Some(_)`, `Ok(_)`, `Err(_)`, qualified
/// spellings) become [`DefValue::Variant`]; everything else (other
/// calls, arithmetic, floats, paths like `Foo::BAR`) is `None`.
fn rhs_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    match node.kind() {
        "parenthesized_expression" => node
            .named_children(&mut node.walk())
            .next()
            .and_then(|inner| rhs_value(inner, source)),
        "integer_literal" => {
            rust_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i)))
        }
        // `-<int>` / `+<int>`: `negative_literal` only appears in
        // patterns, so expression negation is a `unary_expression`.
        "unary_expression" => unary_def_value(node, source),
        "binary_expression" => binary_def_value(node, source),
        "boolean_literal" => Some(DefValue::Const(ConstValue::Bool(
            node_text(&node, source) == "true",
        ))),
        "string_literal" | "char_literal" => {
            let text = node_text(&node, source);
            let inner = text
                .strip_prefix('"')
                .or_else(|| text.strip_prefix('\''))
                .and_then(|t| t.strip_suffix(|c| c == '"' || c == '\''))
                .unwrap_or(text);
            Some(DefValue::Const(ConstValue::Str(inner.to_string())))
        }
        "raw_string_literal" => {
            let text = node_text(&node, source);
            let start = text.find('"')?;
            let end = text.rfind('"')?;
            if end <= start {
                return None;
            }
            Some(DefValue::Const(ConstValue::Str(
                text[start + 1..end].to_string(),
            )))
        }
        "identifier" => {
            let text = node_text(&node, source);
            // `None` is the `Option::None` variant, not a variable
            // copy — record it as variant state (capability X12).
            // Spelling-based match: a user-defined `None` const is a
            // documented false-positive source (see
            // `docs/decisions/option-state-analysis.md`).
            if text == "None" {
                Some(option_variant("None"))
            } else {
                Some(DefValue::Var(text.to_string()))
            }
        }
        "scoped_identifier" => option_none_path(node, source),
        "call_expression" => variant_call(node, source),
        _ => None,
    }
}

/// `DefValue::Variant` for the `Option::None` variant under the
/// canonical `Option` enum path.
fn option_variant(variant: &str) -> DefValue {
    variant_def("Option", variant)
}

/// `DefValue::Variant` recording the spelled enum path and variant
/// name (capability X12 — the analysis layer normalizes paths).
fn variant_def(enum_: &str, variant: &str) -> DefValue {
    DefValue::Variant(VariantValue {
        enum_: enum_.to_string(),
        variant: variant.to_string(),
    })
}

/// Path segments of a `::`-separated node's text (`a::b::C` →
/// `["a", "b", "C"]`).
fn path_segments(node: Node, source: &str) -> Vec<String> {
    node_text(&node, source)
        .split("::")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// `x = Option::None` / `x = std::option::Option::None` /
/// `x = core::option::Option::None` → `DefValue::Variant`. Any path
/// whose last segment is `None` and which contains an `Option`
/// segment qualifies; the enum path is recorded as spelled minus the
/// variant segment.
fn option_none_path(node: Node, source: &str) -> Option<DefValue> {
    let segs = path_segments(node, source);
    let (last, prefix) = segs.split_last()?;
    if last == "None" && prefix.iter().any(|s| s == "Option") {
        return Some(DefValue::Variant(VariantValue {
            enum_: prefix.join("::"),
            variant: "None".to_string(),
        }));
    }
    None
}

/// Bare prelude variant constructors: `Some` → `Option::Some`,
/// `Ok`/`Err` → `Result::Ok`/`Result::Err`. Returns the canonical
/// enum path and variant name for a bare-identifier callee.
fn bare_variant(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "Some" => Some(("Option", "Some")),
        "Ok" => Some(("Result", "Ok")),
        "Err" => Some(("Result", "Err")),
        _ => None,
    }
}

/// Qualified variant constructors: the last path segment selects the
/// variant and a matching enum segment must appear in the prefix —
/// `Some` requires `Option`, `Ok`/`Err` require `Result` (so
/// `std::result::Result::Ok` qualifies but `foo::Ok` does not). The
/// enum path is recorded as spelled minus the variant segment.
fn qualified_variant<'a>(last: &str, prefix: &[String]) -> Option<(String, &'a str)> {
    let (required, variant) = match last {
        "Some" => ("Option", "Some"),
        "Ok" => ("Result", "Ok"),
        "Err" => ("Result", "Err"),
        _ => return None,
    };
    if prefix.iter().any(|s| s == required) {
        Some((prefix.join("::"), variant))
    } else {
        None
    }
}

/// `x = Some(_)` / `x = Ok(_)` / `x = Err(_)` and qualified spellings
/// (`Option::Some(_)`, `Result::Ok(_)`, `std::result::Result::Err(_)`)
/// → `DefValue::Variant`. The payload is not modeled in this slice.
/// Non-`Option`/`Result` variant spellings and non-matching callees
/// return `None` (unmodeled, as before). Spelling-based match: a
/// user-defined `Ok`/`Err` function or shadowed prelude name is a
/// documented false-positive source (see
/// `docs/decisions/option-state-analysis.md`).
fn variant_call(node: Node, source: &str) -> Option<DefValue> {
    let func = node.child_by_field_name("function")?;
    let (enum_path, variant) = match func.kind() {
        "identifier" => {
            let (enum_, variant) = bare_variant(node_text(&func, source))?;
            (enum_.to_string(), variant)
        }
        "scoped_identifier" => {
            let segs = path_segments(func, source);
            let (last, prefix) = segs.split_last()?;
            qualified_variant(last, prefix)?
        }
        _ => return None,
    };
    Some(variant_def(&enum_path, variant))
}

/// `DefValue::Variant`-shaped value for a variant constructor node
/// in pattern position: bare `Some`/`Ok`/`Err` identifiers and
/// qualified `Option::`/`Result::` paths use the same spelling rules
/// as [`variant_call`].
fn ctor_variant(node: Node, source: &str) -> Option<VariantValue> {
    let (enum_, variant) = match node.kind() {
        "identifier" => {
            let (e, v) = bare_variant(node_text(&node, source))?;
            (e.to_string(), v.to_string())
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            let segs = path_segments(node, source);
            let (last, prefix) = segs.split_last()?;
            let (e, v) = qualified_variant(last, prefix)?;
            (e, v.to_string())
        }
        _ => return None,
    };
    Some(VariantValue { enum_, variant })
}

/// Variant pinned by a unit-variant path pattern (`Option::None`,
/// `std::option::Option::None`) — the path counterpart of
/// [`option_none_path`]. Tuple variants always appear under
/// `tuple_struct_pattern`, handled by [`ctor_variant`].
fn unit_path_variant(node: Node, source: &str) -> Option<VariantValue> {
    let segs = path_segments(node, source);
    let (last, prefix) = segs.split_last()?;
    if last == "None" && prefix.iter().any(|s| s == "Option") {
        Some(VariantValue {
            enum_: prefix.join("::"),
            variant: "None".to_string(),
        })
    } else {
        None
    }
}

/// Variant a `match`/`if let`/`while let` pattern pins its scrutinee
/// to (X12 narrowing), when the pattern is exactly one tracked
/// constructor: bare `None`, tuple `Some(_)`/`Ok(_)`/`Err(_)`, or
/// qualified `Option::`/`Result::` spellings. Or-patterns pin only
/// when *every* alternative pins the same variant (`Some(a) |
/// Some(b)` still proves `Some`; `Some(_) | None` pins nothing).
/// References, struct patterns, wildcards, and bindings return
/// `None`.
fn pattern_variant(node: Node, source: &str) -> Option<VariantValue> {
    match node.kind() {
        "identifier" => (node_text(&node, source) == "None").then(|| VariantValue {
            enum_: "Option".to_string(),
            variant: "None".to_string(),
        }),
        "tuple_struct_pattern" => node
            .named_children(&mut node.walk())
            .next()
            .and_then(|ctor| ctor_variant(ctor, source)),
        "scoped_identifier" | "scoped_type_identifier" => unit_path_variant(node, source),
        "or_pattern" => {
            let mut pinned = None;
            for alt in node.named_children(&mut node.walk()) {
                let v = pattern_variant(alt, source)?;
                match &pinned {
                    None => pinned = Some(v),
                    Some(p) if *p == v => {}
                    _ => return None,
                }
            }
            pinned
        }
        _ => None,
    }
}

/// Variable a `match`/`if let` scrutinee names, when it is a plain
/// identifier — refinements only apply to nameable bindings.
fn scrutinee_var(node: Node, source: &str) -> Option<String> {
    (node.kind() == "identifier").then(|| node_text(&node, source).to_string())
}

/// `(variable, variant)` pairs a `let_condition` pins on the positive
/// branch: `let PAT = var` where `PAT` is a tracked variant
/// constructor and `var` a plain identifier.
fn let_refinement(cond: Node, source: &str) -> Option<(String, VariantValue)> {
    if cond.kind() != "let_condition" {
        return None;
    }
    let value = cond.child_by_field_name("value")?;
    let pat = cond.child_by_field_name("pattern")?;
    let var = scrutinee_var(value, source)?;
    let variant = pattern_variant(pat, source)?;
    Some((var, variant))
}

/// `(variable, variant)` refinements an `if`/`while` condition pins
/// on its positive branch — one per `let_condition`, including each
/// member of a `let_chain` (`if let A = x && let B = y` requires
/// both matches).
fn condition_refinements(cond: Node, source: &str) -> Vec<(String, VariantValue)> {
    match cond.kind() {
        "let_chain" => cond
            .named_children(&mut cond.walk())
            .filter(|c| c.kind() == "let_condition")
            .filter_map(|c| let_refinement(c, source))
            .collect(),
        _ => let_refinement(cond, source).into_iter().collect(),
    }
}

/// The two-variant complement of a tracked [`VariantValue`] —
/// `Some`↔`None` under an `Option` path, `Ok`↔`Err` under `Result`.
/// Other enums have no single complement and return `None`.
fn variant_complement(v: &VariantValue) -> Option<VariantValue> {
    let last = v.enum_.rsplit("::").next()?;
    let variant = match (last, v.variant.as_str()) {
        ("Option", "Some") => "None",
        ("Option", "None") => "Some",
        ("Result", "Ok") => "Err",
        ("Result", "Err") => "Ok",
        _ => return None,
    };
    Some(VariantValue {
        enum_: v.enum_.clone(),
        variant: variant.to_string(),
    })
}

/// `true` when `pattern` matches every payload of the variant it
/// pins — only irrefutable sub-patterns allowed: `_`, lowercase
/// bindings, `mut`/`ref`/`&` wrappers, tuples of the same, and `..`.
/// Refutable sub-patterns (literals, paths, nested variant/struct/
/// or/range/slice patterns, uppercase const names) mean the pattern's
/// failure is compatible with other payloads of the same variant, so
/// negative-branch complement reasoning would be unsound.
fn variant_pattern_total(mut pat: Node, source: &str) -> bool {
    loop {
        match pat.kind() {
            "_" | "remaining_field_pattern" => return true,
            "identifier" => {
                return !node_text(&pat, source)
                    .chars()
                    .next()
                    .is_some_and(char::is_uppercase);
            }
            "mut_pattern" | "ref_pattern" | "reference_pattern" => {
                pat = match pat
                    .named_children(&mut pat.walk())
                    .find(|c| c.kind() != "mutable_specifier")
                {
                    Some(inner) => inner,
                    None => return false,
                };
            }
            "tuple_pattern" => {
                return pat
                    .named_children(&mut pat.walk())
                    .all(|c| variant_pattern_total(c, source));
            }
            "tuple_struct_pattern" => {
                // First named child is the constructor; the rest are
                // payload sub-patterns.
                return pat
                    .named_children(&mut pat.walk())
                    .skip(1)
                    .all(|c| variant_pattern_total(c, source));
            }
            "or_pattern" => {
                return pat
                    .named_children(&mut pat.walk())
                    .all(|c| variant_pattern_total(c, source));
            }
            _ => return false,
        }
    }
}

/// Per-`match_arm` lowering info for X12 variant narrowing: the arm
/// node, its inner `_pattern` (the `match_pattern`'s `condition`
/// field holds an optional `if` guard instead), the variant the
/// pattern pins, and classification flags used by catch-all
/// negative refinement.
struct MatchArm<'a> {
    node: Node<'a>,
    pat: Option<Node<'a>>,
    guard: Option<Node<'a>>,
    pinned: Option<VariantValue>,
    guarded: bool,
    total: bool,
    catch_all: bool,
    may_match: bool,
}

impl<'a> MatchArm<'a> {
    fn new(arm: Node<'a>, source: &str) -> Self {
        let pat = arm.child_by_field_name("pattern");
        let guard = pat.and_then(|p| p.child_by_field_name("condition"));
        // `children`, not `named_children`: the `_` wildcard is an
        // anonymous node. The pattern precedes the `if` token, so the
        // first child that isn't the guard condition is the pattern.
        let inner = pat.and_then(|p| {
            p.children(&mut p.walk())
                .find(|c| Some(c.id()) != guard.map(|g| g.id()))
        });
        Self {
            node: arm,
            pat: inner,
            guard,
            pinned: inner.and_then(|p| pattern_variant(p, source)),
            guarded: guard.is_some(),
            total: inner.is_some_and(|p| variant_pattern_total(p, source)),
            catch_all: inner.is_some_and(|p| catch_all_pattern(p, source)),
            may_match: inner.is_some_and(|p| pattern_may_match_variant(p, source)),
        }
    }
}

/// Method names that panic on the "wrong" variant — X9 may-panic
/// producers recorded as `error_edges` by [`Builder::panic_method_edges`].
const PANIC_METHODS: &[&str] = &["unwrap", "expect", "unwrap_err", "expect_err"];

/// `call_expression` nodes under `node` invoking a [`PANIC_METHODS`]
/// receiver method. Descends into every child except closures and
/// async blocks (separate graphs); control-flow subexpressions are
/// included — where they lower separately their own `gen_expr`
/// visits record the precise block, and the extra edge from the
/// enclosing block is a sound may-edge.
fn panic_method_calls<'a>(node: Node<'a>, source: &str, out: &mut Vec<Node<'a>>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if matches!(node.kind(), "closure_expression" | "async_block") {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(func) = node.child_by_field_name("function") {
            if func.kind() == "field_expression" {
                if let Some(field) = func.child_by_field_name("field") {
                    if PANIC_METHODS.contains(&node_text(&field, source)) {
                        out.push(node);
                    }
                }
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        panic_method_calls(child, source, out);
    }
}

/// [`PanicCall`] sites inside macro `token_tree`s under `node`.
/// Token-tree contents are flat tokens — `x.unwrap()` inside
/// `println!("{}", x.unwrap())` appears as
/// `identifier . identifier token_tree` — so
/// [`panic_method_calls`]'s `call_expression` matching cannot see
/// them. Same descent rules as [`panic_method_calls`].
fn panic_token_calls<'a>(node: Node<'a>, source: &str, out: &mut Vec<PanicCall>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if matches!(node.kind(), "closure_expression" | "async_block") {
        return;
    }
    if node.kind() == "token_tree" {
        panic_calls_in_token_tree(node, source, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        panic_token_calls(child, source, out);
    }
}

/// Scan one macro `token_tree` for `recv.method(..)` shapes and
/// record [`PanicCall`]s for [`PANIC_METHODS`]. Mirrors
/// [`push_trait_uses_in_token_tree`]'s `IDENT . IDENT (..)` window,
/// plus a `token_tree . IDENT (..)` arm for receivers ending in `)`
/// or `]` (`x.unwrap().unwrap()`, `(x).unwrap()`, `v[0].unwrap()`).
/// Those receivers aren't nameable variables, so they record
/// `receiver: None` and stay unsuppressible — missing a chained call
/// would let a proven-safe outer receiver suppress an edge whose
/// inner panic is unproven. The `IDENT` receiver counts as a plain
/// variable only when the token before it is not `.`/`::` —
/// `self.x.unwrap()` spells `self . x . unwrap` and `x` there is a
/// field, not the local `x`.
fn panic_calls_in_token_tree(tt: Node, source: &str, out: &mut Vec<PanicCall>) {
    let children: Vec<Node> = tt.children(&mut tt.walk()).collect();
    for (i, w) in children.windows(4).enumerate() {
        if w[1].kind() != "."
            || w[2].kind() != "identifier"
            || !PANIC_METHODS.contains(&node_text(&w[2], source))
            || w[3].kind() != "token_tree"
            || !node_text(&w[3], source).starts_with('(')
        {
            continue;
        }
        let method = node_text(&w[2], source).to_string();
        match w[0].kind() {
            "identifier"
                if i == 0 || !matches!(node_text(&children[i - 1], source), "." | "::") =>
            {
                out.push(PanicCall {
                    method,
                    receiver: Some(node_text(&w[0], source).to_string()),
                    pos: Some(pos_of(&w[0])),
                });
            }
            "identifier" | "token_tree" => out.push(PanicCall {
                method,
                receiver: None,
                pos: Some(pos_of(&w[0])),
            }),
            _ => {}
        }
    }
}

/// Summarize one panic-method `call_expression` for
/// [`ErrorEdge::panic_calls`]: the method name plus the receiver
/// variable when the receiver expression is a plain identifier.
fn panic_call_info(call: Node, source: &str) -> PanicCall {
    let mut method = String::new();
    let mut receiver = None;
    if let Some(func) = call.child_by_field_name("function") {
        if func.kind() == "field_expression" {
            if let Some(field) = func.child_by_field_name("field") {
                method = node_text(&field, source).to_string();
            }
            if let Some(value) = func.child_by_field_name("value") {
                if value.kind() == "identifier" {
                    receiver = Some(node_text(&value, source).to_string());
                }
            }
        }
    }
    PanicCall {
        method,
        receiver,
        pos: Some(pos_of(&call)),
    }
}

/// `true` when `pattern` matches every value regardless of type —
/// `_`, a lowercase identifier binding, or `mut`/`ref`/`&` wrappers
/// thereof. `None` and other uppercase consts are not catch-alls.
fn catch_all_pattern(mut pat: Node, source: &str) -> bool {
    loop {
        match pat.kind() {
            "_" => return true,
            "identifier" => {
                return !node_text(&pat, source)
                    .chars()
                    .next()
                    .is_some_and(char::is_uppercase);
            }
            "mut_pattern" | "ref_pattern" | "reference_pattern" => {
                pat = match pat
                    .named_children(&mut pat.walk())
                    .find(|c| c.kind() != "mutable_specifier")
                {
                    Some(inner) => inner,
                    None => return false,
                };
            }
            _ => return false,
        }
    }
}

/// Conservative "could this pattern match an `Option`/`Result`
/// variant value" check for catch-all negative refinement: or-patterns
/// and unresolved paths/consts may; literals, tuples, slices, struct
/// and untracked tuple-struct patterns, and ranges cannot (they match
/// other types). Unknown kinds disqualify.
fn pattern_may_match_variant(pat: Node, source: &str) -> bool {
    match pat.kind() {
        "or_pattern" | "scoped_identifier" | "scoped_type_identifier" => true,
        "identifier" => node_text(&pat, source)
            .chars()
            .next()
            .is_some_and(char::is_uppercase),
        k if k.contains("literal")
            || matches!(
                k,
                "true"
                    | "false"
                    | "tuple_pattern"
                    | "slice_pattern"
                    | "struct_pattern"
                    | "tuple_struct_pattern"
                    | "range_pattern"
            ) =>
        {
            false
        }
        _ => true,
    }
}

/// Variant a catch-all `match` arm pins its scrutinee to (X12 negative
/// narrowing): the arm is reached only when every *preceding* arm
/// failed, so when exactly one variant is excluded by a preceding
/// unguarded arm that covers its whole variant, the scrutinee must be
/// the two-variant complement. An arm covers its whole variant when
/// its pattern is payload-total (`variant_pattern_total`) or a unit
/// variant (`None`, `Option::None` — no payload to be refutable);
/// refutable payloads (`Some(5)`) exclude nothing. Bails when an
/// earlier arm is itself a catch-all (this arm unreachable), when any
/// unpinned preceding arm could match a tracked variant value
/// (or-patterns, unresolved paths), or when zero/multiple variants
/// are excluded.
fn match_catch_all_refinement(preceding: &[MatchArm]) -> Option<VariantValue> {
    let mut excluded: Vec<VariantValue> = Vec::new();
    for arm in preceding {
        if arm.catch_all {
            return None;
        }
        if let Some(v) = &arm.pinned {
            let covers_variant = arm.total
                || arm.pat.is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "identifier" | "scoped_identifier" | "scoped_type_identifier"
                    )
                });
            if !arm.guarded && covers_variant && !excluded.contains(v) {
                excluded.push(v.clone());
            }
        } else if arm.may_match {
            return None;
        }
    }
    if excluded.len() != 1 {
        return None;
    }
    variant_complement(&excluded[0])
}

/// `(variable, complement variant)` an `if let` condition pins on its
/// `else` branch (X12 negative narrowing): the condition must be a
/// lone `let_condition` (a `let_chain`'s else is ambiguous — any
/// member may have failed), the pattern payload-total, and the enum
/// two-variant (`Option`/`Result`).
fn let_negative_refinement(cond: Node, source: &str) -> Option<(String, VariantValue)> {
    if cond.kind() != "let_condition" {
        return None;
    }
    let pat = cond.child_by_field_name("pattern")?;
    let (var, variant) = let_refinement(cond, source)?;
    if !variant_pattern_total(pat, source) {
        return None;
    }
    let complement = variant_complement(&variant)?;
    Some((var, complement))
}

/// `(scrutinee variable, matched variant)` a `let ... else`
/// declaration pins on its continuation (X12 narrowing): `PAT` must
/// be a tracked variant pattern and the value a plain identifier.
fn let_else_narrowing(
    pattern: Option<Node>,
    value: Option<Node>,
    source: &str,
) -> Option<(String, VariantValue)> {
    let var = scrutinee_var(value?, source)?;
    let variant = pattern_variant(pattern?, source)?;
    Some((var, variant))
}

/// `-x`/`!x`/`+x` summaries: negation of an integer literal stays a
/// [`DefValue::Const`] fast path; general operands become
/// [`DefValue::Expr`] unary/binary trees evaluated during constant
/// propagation.
fn unary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let op = node
        .children(&mut node.walk())
        .find(|c| !c.is_named())
        .map(|c| node_text(&c, source))?;
    let arg = node.named_children(&mut node.walk()).next()?;
    let mut inner = arg;
    while inner.kind() == "parenthesized_expression" {
        inner = inner.named_children(&mut inner.walk()).next()?;
    }
    if inner.kind() == "integer_literal" && matches!(op, "-" | "+") {
        let v = rust_int(node_text(&inner, source))?;
        return Some(DefValue::Const(ConstValue::Int(if op == "-" {
            -v
        } else {
            v
        })));
    }
    let unop = match op {
        "-" => UnOp::Neg,
        "!" => UnOp::Not,
        "+" => return rhs_value(arg, source),
        _ => return None,
    };
    Some(DefValue::Expr(Expr::Unary {
        op: unop,
        expr: Box::new(def_to_expr(rhs_value(arg, source)?)),
    }))
}

/// Summarize a `binary_expression` into [`DefValue::Expr`] when both
/// operands are themselves summarizable.
fn binary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let (op_text, left, right) = binary_parts(node, source)?;
    let op = binop(op_text)?;
    Some(DefValue::Expr(Expr::Binary {
        op,
        lhs: Box::new(def_to_expr(rhs_value(left, source)?)),
        rhs: Box::new(def_to_expr(rhs_value(right, source)?)),
    }))
}

/// Extract `(operator text, left, right)` from a binary-expression
/// node, tolerating grammars that expose `left`/`right`/`operator`
/// fields differently.
fn binary_parts<'s, 't>(node: Node<'t>, source: &'s str) -> Option<(&'s str, Node<'t>, Node<'t>)> {
    let left = node
        .child_by_field_name("left")
        .or_else(|| node.named_children(&mut node.walk()).next())?;
    let right = node
        .child_by_field_name("right")
        .or_else(|| node.named_children(&mut node.walk()).last())?;
    let op = node
        .child_by_field_name("operator")
        .map(|n| node_text(&n, source))
        .or_else(|| {
            node.children(&mut node.walk())
                .find(|c| !c.is_named())
                .map(|c| node_text(&c, source))
        })?;
    Some((op, left, right))
}

/// Map an operator token to a [`BinOp`]; unsupported operators
/// (bitwise, shifts, comparisons like `===`-family extras) return
/// `None`.
fn binop(text: &str) -> Option<BinOp> {
    Some(match text {
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Rem,
        "==" | "===" => BinOp::Eq,
        "!=" | "!==" => BinOp::Ne,
        "<" => BinOp::Lt,
        "<=" => BinOp::Le,
        ">" => BinOp::Gt,
        ">=" => BinOp::Ge,
        "&&" | "and" => BinOp::And,
        "||" | "or" => BinOp::Or,
        _ => return None,
    })
}

/// Convert a [`DefValue`] leaf summary into an [`Expr`] operand.
fn def_to_expr(d: DefValue) -> Expr {
    match d {
        DefValue::Const(c) => Expr::Const(c),
        DefValue::Var(v) => Expr::Var(v),
        DefValue::Variant(v) => Expr::Variant(v),
        DefValue::Expr(e) => e,
    }
}

/// Summarize an expression node into an [`Expr`] tree for call
/// arguments, receivers, and return operands — the same syntactic
/// subset [`rhs_value`] handles for definition right-hand sides.
/// `&expr`/`&mut expr` unwrap to the operand: a reference call
/// argument carries the referent's value for sink attribution.
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    if node.kind() == "reference_expression" {
        let inner = node
            .named_children(&mut node.walk())
            .find(|c| !matches!(c.kind(), "mutable_specifier" | "lifetime"))?;
        return expr_summary(inner, source);
    }
    rhs_value(node, source).map(def_to_expr)
}

/// Whether `expr` mentions `var` anywhere (recursive).
fn expr_has_var(expr: &Expr, var: &str) -> bool {
    match expr {
        Expr::Var(v) => v == var,
        Expr::Unary { expr, .. } => expr_has_var(expr, var),
        Expr::Binary { lhs, rhs, .. } => expr_has_var(lhs, var) || expr_has_var(rhs, var),
        _ => false,
    }
}

/// Collect [`CallRecord`]s from an expression subtree: every
/// `call_expression` node contributes one record, and the walk
/// descends into it so nested calls (arguments, receivers) are
/// recorded separately.
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallRecord>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "call_expression" {
        if let Some(rec) = call_record(node, source) {
            out.push(rec);
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

/// Build a [`CallRecord`] for a `call_expression` node. `x.f(...)`
/// (a `field_expression` callee) is a method call whose receiver is
/// summarized separately; every other callee form is a path call.
/// Arguments keep positional alignment: unsummarizable arguments
/// record `None`.
fn call_record(node: Node, source: &str) -> Option<CallRecord> {
    let func = node.child_by_field_name("function")?;
    let method = func.kind() == "field_expression";
    let receiver = if method {
        func.child_by_field_name("value")
            .or_else(|| func.named_children(&mut func.walk()).next())
            .and_then(|v| expr_summary(v, source))
    } else {
        None
    };
    let mut args = Vec::new();
    if let Some(arguments) = node.child_by_field_name("arguments") {
        let mut cursor = arguments.walk();
        for arg in arguments.named_children(&mut cursor) {
            args.push(expr_summary(arg, source));
        }
    }
    Some(CallRecord {
        callee: node_text(&func, source).to_string(),
        method,
        receiver,
        args,
        pos: pos_of(&node),
    })
}

/// Whether a block's last named child is a statement/item rather
/// than a tail expression — used to find implicit return values.
fn is_tail_statement(kind: &str) -> bool {
    matches!(
        kind,
        "let_declaration"
            | "expression_statement"
            | "return_expression"
            | "break_expression"
            | "continue_expression"
    ) || is_item_or_comment(kind)
}

/// Record a block body's tail expression as a [`ReturnValue`] marker
/// statement on the live fallthrough path, so summaries evaluate it
/// against the final environment.
fn record_tail_return(b: &mut CfgBuilder, body: Node, source: &str) {
    let tail = body
        .named_children(&mut body.walk())
        .last()
        .filter(|c| !is_tail_statement(c.kind()));
    let Some(tail) = tail else { return };
    let rv = ReturnValue {
        expr: expr_summary(tail, source),
        unit: false,
        pos: pos_of(&tail),
    };
    b.emit(Statement {
        returns: vec![rv],
        ..Default::default()
    });
}

/// Parse a Rust `integer_literal` as `i64`: decimal/`0x`/`0b`/`0o`
/// radixes, `_` separators, and integer type suffixes (`u32`, `i64`,
/// `usize`, ...). Floats and out-of-range values return `None`.
fn rust_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    // Candidate digit strings: the literal itself plus, when a known
    // integer type suffix is present, the literal minus that suffix.
    let mut candidates = vec![t.as_str()];
    for suffix in [
        "usize", "isize", "u128", "i128", "u64", "i64", "u32", "i32", "u16", "i16", "u8", "i8",
    ] {
        if let Some(stripped) = t.strip_suffix(suffix) {
            candidates.push(stripped);
        }
    }
    for cand in candidates {
        let (radix, digits) = if let Some(h) = cand.strip_prefix("0x") {
            (16, h)
        } else if let Some(b) = cand.strip_prefix("0b") {
            (2, b)
        } else if let Some(o) = cand.strip_prefix("0o") {
            (8, o)
        } else {
            (10, cand)
        };
        if digits.is_empty() || digits.contains(['.', 'e', 'E']) {
            continue;
        }
        if let Ok(v) = i64::from_str_radix(digits, radix) {
            return Some(v);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(rel: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/vertical-slice")
            .join(rel)
    }

    fn parse(rel: &str) -> RustFile {
        RustFile::parse(&fixture(rel)).unwrap()
    }

    fn graph_for<'a>(graphs: &'a [FunctionGraph], name: &str) -> &'a FunctionGraph {
        graphs
            .iter()
            .find(|g| g.name == name)
            .unwrap_or_else(|| panic!("no function named {name}"))
    }

    #[test]
    fn extracts_graph_for_fixture_main() {
        let f = parse("app/src/main.rs");
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 1);
        let g = &graphs[0];
        assert_eq!(g.name, "main");
        assert!(
            g.blocks.len() > 3,
            "expected CFG blocks, got {}",
            g.blocks.len()
        );
        // Every successor index must be valid.
        for b in &g.blocks {
            for &s in &b.successors {
                assert!(s < g.blocks.len());
            }
        }
    }

    #[test]
    fn params_become_entry_defs() {
        let src = "fn add(a: i32, b: i32) -> i32 { a + b }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let entry = &g.blocks[g.entry];
        let def_names: Vec<&str> = entry
            .statements
            .iter()
            .flat_map(|s| s.defs.iter().map(|d| d.variable.as_str()))
            .collect();
        assert_eq!(def_names, vec!["a", "b"]);
        // `a + b` tail expression: two uses.
        let uses: Vec<&str> = entry
            .statements
            .iter()
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert_eq!(uses, vec!["a", "b"]);
    }

    /// Compound expressions in read positions (let RHS, conditions,
    /// call arguments, tail expressions) are recorded as `ExprUse`s,
    /// and `available_expressions` reports per-site availability.
    #[test]
    fn records_compound_expression_uses() {
        use strata_core::dataflow::available_expressions;

        let src = "fn f(a: i32, b: i32) -> i32 {\n\
                   let s = a + b;\n\
                   if a + b > 0 { g(a + b); }\n\
                   a * b\n\
                   }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        let add = || Expr::Binary {
            op: BinOp::Add,
            lhs: Box::new(Expr::Var("a".into())),
            rhs: Box::new(Expr::Var("b".into())),
        };
        let mul = || Expr::Binary {
            op: BinOp::Mul,
            lhs: Box::new(Expr::Var("a".into())),
            rhs: Box::new(Expr::Var("b".into())),
        };

        let recorded: Vec<&Expr> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.expr_uses.iter().map(|u| &u.expr))
            .collect();
        assert_eq!(recorded.iter().filter(|e| ***e == add()).count(), 3);
        assert!(recorded.iter().any(|e| **e == mul()));

        let results = available_expressions(&g);
        let uses: Vec<_> = results.iter().flat_map(|b| b.expr_uses.iter()).collect();
        let add_uses: Vec<_> = uses.iter().filter(|u| u.expr == add()).collect();
        assert_eq!(add_uses.len(), 3);
        assert_eq!(
            add_uses.iter().filter(|u| u.available).count(),
            2,
            "condition and call-arg reads should see a + b as available"
        );
        assert!(uses.iter().any(|u| u.expr == mul() && !u.available));
    }

    #[test]
    fn cfg_attributes_become_function_variants() {
        let src = r#"
#[cfg(feature = "serde")]
fn gated() {}

#[cfg(all(unix, target_os = "linux"))]
fn compound() {}

fn plain() {}

#[cfg(windows)]
mod inner {
    fn nested() {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("cfg.rs"), src.to_string());
        let graphs = function_graphs_with_variants(&f);
        let variant_for = |name: &str| {
            graphs
                .iter()
                .find(|(graph, _)| graph.name == name)
                .map(|(_, variant)| variant)
                .unwrap_or_else(|| panic!("no function named {name}"))
        };

        let gated = variant_for("gated");
        assert_eq!(gated.features, ["serde".to_string()].into_iter().collect());
        let compound = variant_for("compound");
        assert!(compound.features.contains("unix"));
        assert!(compound.features.contains("target_os=linux"));
        assert!(variant_for("plain").is_agnostic());
        // The `mod inner` gate is inherited by the nested function.
        assert_eq!(
            variant_for("nested").features,
            ["windows".to_string()].into_iter().collect()
        );
    }

    #[test]
    fn cfg_attr_and_inner_cfg_become_function_variants() {
        let src = r#"
#![cfg(feature = "alloc")]

#[cfg_attr(feature = "x", cfg(unix))]
fn gated() {}

mod inner {
    #![cfg(windows)]

    fn nested() {}
}
"#;
        let f = RustFile::parse_str(PathBuf::from("cfg.rs"), src.to_string());
        let graphs = function_graphs_with_variants(&f);
        let variant_for = |name: &str| {
            graphs
                .iter()
                .find(|(graph, _)| graph.name == name)
                .map(|(_, variant)| variant)
                .unwrap_or_else(|| panic!("no function named {name}"))
        };

        // Crate-level `#![cfg]` applies everywhere; the cfg_attr guard
        // `feature = "x"` is not a constraint, the applied `cfg(unix)` is.
        let gated = variant_for("gated");
        assert!(gated.features.contains("alloc"));
        assert!(gated.features.contains("unix"));
        assert!(!gated.features.contains("x"));
        // The mod's inner `#![cfg]` conjoins with the crate-level gate.
        let nested = variant_for("nested");
        assert!(nested.features.contains("alloc"));
        assert!(nested.features.contains("windows"));
    }

    #[test]
    fn if_else_expression_records_uses() {
        // `if` in value position lowers to real branches: the
        // condition and each arm's tail uses land in separate blocks.
        let src = r#"
fn f(x: i32) -> i32 {
    let y = if x > 0 { x } else { -x };
    y
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let x_uses = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .filter(|u| u.variable == "x")
            .count();
        assert_eq!(x_uses, 3, "condition and both arms use x");
        // The binding distributes to each arm's leaf: two `y` defs,
        // one per arm exit, each carrying the arm tail's summary —
        // no single join definition.
        let y_defs: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "y")
            .collect();
        assert_eq!(y_defs.len(), 2);
        assert!(y_defs.iter().all(|d| d.value.is_some()));
        let entry = &g.blocks[g.entry];
        assert!(!entry
            .statements
            .iter()
            .flat_map(|s| s.defs.iter())
            .any(|d| d.variable == "y"));
    }

    #[test]
    fn value_position_if_arms_bind_definitions() {
        // Definitions inside `if` arms reach the join and subsequent
        // uses — previously they were not modeled at all.
        let src = r#"
fn f(c: bool) {
    let y = if c { let a = 1; a } else { let a = 2; a };
    let z = a;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // Both arm `let a` defs exist (rows 2 and 3 — the arms are on
        // the `let y` line; distinguish by column instead: two defs
        // total for `a` inside the if, plus none for `z`'s use).
        let a_defs: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "a")
            .collect();
        assert_eq!(a_defs.len(), 2, "both arm bindings modeled");
        // The post-let use of `a` (row 3) may see either arm's def —
        // name-only identity leaks the arm-local binding, which is
        // the documented approximation.
        assert_eq!(reaching_rows(&g, "a", 3).len(), 2);
    }

    /// `let x = if ..` / `let x = match ..` distribute the binding
    /// to each value-producing leaf, so arm results carry their own
    /// `DefValue` summaries — interval analysis sees `[0, 10]`
    /// instead of `Top`.
    #[test]
    fn value_position_control_flow_binds_per_arm_values() {
        use strata_core::dataflow::interval_analysis;

        let src = r#"
fn f(c: bool) {
    let x = if c { 0 } else { 10 };
    let y = match c { true => 1, false => 4 };
    let z = x + y;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        // Two `x` defs (one per if arm), two `y` defs (one per match
        // arm), each with a constant `DefValue`; no join fallback.
        for var in ["x", "y"] {
            let defs: Vec<_> = g
                .blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .filter(|d| d.variable == var)
                .collect();
            assert_eq!(defs.len(), 2, "{var}: one def per arm");
            assert!(defs.iter().all(|d| d.value.is_some()));
        }

        // `x + y` uses see the joined arm intervals: x in [0, 10].
        let facts = interval_analysis(&g);
        let x_use = facts
            .iter()
            .find(|f| f.variable == "x")
            .expect("expected interval fact for x");
        assert_eq!((x_use.lo, x_use.hi), (Some(0), Some(10)));
        let y_use = facts
            .iter()
            .find(|f| f.variable == "y")
            .expect("expected interval fact for y");
        assert_eq!((y_use.lo, y_use.hi), (Some(1), Some(4)));
    }

    /// Taint analysis over real lowering: parameter bindings and call
    /// results are `value: None` sources; `Var`/`Expr` defs propagate
    /// them to downstream uses.
    #[test]
    fn taint_analysis_tracks_unmodeled_def_sources() {
        use strata_core::dataflow::taint_analysis;

        let src = r#"
fn g(x: i32) -> i32 {
    x + 1
}
fn f() {
    let a = g(1);
    let b = a * 2;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graphs.iter().find(|g| g.name == "g").unwrap();
        let fgraph = graphs.iter().find(|g| g.name == "f").unwrap();

        // In `g`, the parameter `x` is an unmodeled source; its use in
        // `x + 1` is tainted by the parameter definition.
        let g_tainted = taint_analysis(g);
        assert!(g_tainted.iter().any(|t| t.variable == "x"));

        // In `f`, `a`'s call-result def is a source; the `a` read in
        // `a * 2` is tainted by it.
        let f_tainted = taint_analysis(fgraph);
        let a_use = f_tainted
            .iter()
            .find(|t| t.variable == "a")
            .expect("expected tainted use of a");
        assert_eq!(a_use.sources.len(), 1);
        assert_eq!(a_use.sources[0].variable, "a");
    }

    #[test]
    fn value_position_match_lowers_arms() {
        let src = r#"
fn f(v: Option<i32>) -> i32 {
    let y = match v {
        Some(n) => n,
        None => 0,
    };
    y
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // `n` is bound by the match arm pattern and used by the arm
        // value.
        let n_defs: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "n")
            .collect();
        assert_eq!(n_defs.len(), 1);
        assert!(all_uses(&g).contains(&"v"));
        assert!(all_uses(&g).contains(&"n"));
    }

    #[test]
    fn value_position_guard_lowers_branches() {
        let src = r#"
fn f(c: bool, p: bool, q: bool) -> i32 {
    match 1 {
        _ if if c { p } else { q } => 1,
        _ => 0,
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The guard's `if` lowers to real branches: `p` and `q` are
        // used in different blocks, both reached from the `c` block.
        let c_blk = block_with_use(&g, "c").id;
        let p_blk = block_with_use(&g, "p").id;
        let q_blk = block_with_use(&g, "q").id;
        assert_ne!(p_blk, q_blk);
        assert!(g.blocks[c_blk].successors.contains(&p_blk));
        assert!(g.blocks[c_blk].successors.contains(&q_blk));
    }

    #[test]
    fn let_chain_guard_binds_pattern_and_uses_value() {
        let src = r#"
fn f(o: Option<i32>) -> i32 {
    match 1 {
        _ if let Some(z) = o && z > 0 => z,
        _ => 0,
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The let-chain guard binds `z` (not a use) and uses `o`;
        // `z` is then used by the arm value.
        assert!(all_defs(&g).contains(&"z"));
        assert!(all_uses(&g).contains(&"o"));
        assert!(all_uses(&g).contains(&"z"));
    }

    #[test]
    fn nested_item_binds_name_definition() {
        let src = r#"
fn outer() {
    fn inner(x: i32) -> i32 { x + 1 }
    struct Local;
    let y = inner(2);
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        // `inner` lowers to its own graph and binds a definition in
        // `outer`; `Local` binds too. Both names reach the `inner`
        // call site.
        let outer = graphs.iter().find(|g| g.name == "outer").unwrap();
        let defs: Vec<&str> = all_defs(outer);
        assert!(defs.contains(&"inner") && defs.contains(&"Local"));
        assert!(graphs.iter().any(|g| g.name == "inner"));
        assert_eq!(reaching_rows(outer, "inner", 4), vec![2]);
    }

    #[test]
    fn let_chain_condition_binds_patterns() {
        let src = r#"
fn f(x: Option<i32>, y: Option<i32>) -> i32 {
    if let Some(a) = x && let Some(b) = y {
        a + b
    } else {
        0
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // Each `let_condition` in the chain binds its pattern; the
        // scrutinees are uses.
        for name in ["a", "b"] {
            assert!(all_defs(&g).contains(&name), "missing def {name}");
        }
        assert!(all_uses(&g).contains(&"x") && all_uses(&g).contains(&"y"));
        assert_eq!(reaching_rows(&g, "a", 3), vec![2]);
        assert_eq!(reaching_rows(&g, "b", 3), vec![2]);
    }

    #[test]
    fn use_declaration_binds_imported_names() {
        let src = r#"
fn f() {
    extern crate alloc as al;
    use a::helper;
    use b::{c as d, e::{self, f}, g::*};
    helper();
    d();
    e();
    f();
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // Leaf names, `as` aliases, and `self` items (binding the
        // parent path's last segment) all bind; the `*` wildcard
        // binds nothing.
        for name in ["helper", "d", "e", "f", "al"] {
            assert!(all_defs(&g).contains(&name), "missing def {name}");
        }
        assert!(!all_defs(&g).contains(&"alloc"));
        assert!(!all_defs(&g).contains(&"g"));
        assert!(!all_defs(&g).contains(&"b"));
        assert_eq!(reaching_rows(&g, "helper", 5), vec![3]);
        assert_eq!(reaching_rows(&g, "e", 7), vec![4]);
    }

    #[test]
    fn assignment_rhs_control_flow_binds_target_on_join() {
        let src = r#"
fn f(c: bool) {
    let mut x = 0;
    x = if c { 1 } else { 2 };
    let y = x;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // `x` is defined by `let mut x` (row 2) and the assignment
        // (row 3); the `let y = x` use (row 4) reaches only the
        // assignment def — the if-join kills the earlier def.
        assert_eq!(reaching_rows(&g, "x", 4), vec![3]);
    }

    #[test]
    fn return_with_control_flow_operand_lowers_branches() {
        let src = r#"
fn f(c: bool, a: i32, b: i32) -> i32 {
    return if c { a } else { b };
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        assert!(uses.contains(&"c") && uses.contains(&"a") && uses.contains(&"b"));
        // Both arm exits dead-end at the join (no successors), which
        // itself has no successors — the return kills the path.
        let join_sinks: Vec<_> = g
            .blocks
            .iter()
            .filter(|b| b.successors.is_empty())
            .collect();
        assert!(!join_sinks.is_empty());
    }

    #[test]
    fn for_iterable_control_flow_lowers_before_loop() {
        let src = r#"
fn f(c: bool, v1: Vec<i32>, v2: Vec<i32>) {
    for i in if c { v1 } else { v2 } {
        work(i);
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The iterable's `if` produces real branches; `i` is still
        // bound by the for pattern and `work` is still called.
        assert!(all_defs(&g).contains(&"i"));
        assert!(all_uses(&g).contains(&"work"));
        assert!(all_uses(&g).contains(&"v1") && all_uses(&g).contains(&"v2"));
    }

    #[test]
    fn match_scrutinee_control_flow_lowers_before_arms() {
        let src = r#"
fn f(c: bool, a: i32, b: i32) {
    match if c { a } else { b } {
        0 => one(),
        _ => other(),
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(all_uses(&g).contains(&"a") && all_uses(&g).contains(&"b"));
        assert!(all_uses(&g).contains(&"one") && all_uses(&g).contains(&"other"));
        // The scrutinee's if-join feeds both arms: `a`/`b` uses are
        // not in the same block as the arm bodies.
        let arm_block = block_with_use(&g, "one");
        assert!(!arm_block
            .statements
            .iter()
            .flat_map(|s| s.uses.iter())
            .any(|u| u.variable == "a" || u.variable == "b"));
    }

    #[test]
    fn block_expression_value_lowers_inner_statements() {
        let src = r#"
fn f() -> i32 {
    let x = {
        let a = 1;
        a + 1
    };
    x
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The inner `let a` binds a definition (block scoping is not
        // modeled — documented approximation).
        assert!(all_defs(&g).contains(&"a"));
        assert!(all_defs(&g).contains(&"x"));
    }

    #[test]
    fn for_range_records_induction_bounds() {
        let src = "fn f(n: usize) {\n    for i in 0..n {\n        use_i(i)\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "i");
        assert!(!ind.inclusive);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(0)))));
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));
        // The consumer slice needs region block ids — all must be
        // valid block indices.
        let r = ind.region.expect("induction records region ids");
        for id in [r.header, r.body, r.latch, r.exit] {
            assert!(id < g.blocks.len(), "region id {id} out of range");
        }
    }

    #[test]
    fn for_inclusive_and_open_ranges_record_bounds() {
        let src = "fn f(n: usize) {\n    for i in 1..=n {\n        a(i)\n    }\n    for j in 0.. {\n        b(j)\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 2);
        assert!(g.inductions[0].inclusive);
        assert!(g.inductions[0].end.is_some());
        assert!(g.inductions[1].end.is_none(), "open range has no end");
        assert!(!g.inductions[1].inclusive);
    }

    #[test]
    fn for_range_inclusive_ignores_nested_range_syntax() {
        // A `..=` inside a bound expression must not mark the loop
        // range inclusive — only the top-level operator counts.
        let src = "fn f(n: usize) {\n    for i in g(1..=5)..n {\n        a(i)\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert!(!ind.inclusive, "nested ..= is not the loop operator");
        // Bounds are best-effort `expr_summary`s — a call-expression
        // start summarizes to `None`.
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));
    }

    #[test]
    fn for_non_range_iterable_records_no_induction() {
        let src = "fn f(v: Vec<i32>) {\n    for i in v.iter() {\n        a(i)\n    }\n    for (k, x) in v.iter().enumerate() {\n        b(k, x)\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(g.inductions.is_empty());
    }

    #[test]
    fn while_positive_step_records_induction_bounds() {
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i < n {\n        use_i(i);\n        i = i + 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "i");
        assert!(!ind.inclusive);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(0)))));
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));
        let r = ind.region.expect("induction records region ids");
        for id in [r.header, r.body, r.latch, r.exit] {
            assert!(id < g.blocks.len(), "region id {id} out of range");
        }
    }

    #[test]
    fn while_le_condition_records_inclusive_bound() {
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i <= n {\n        use_i(i);\n        i = i + 2;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        assert!(g.inductions[0].inclusive);
    }

    #[test]
    fn while_compound_step_records_induction_bounds() {
        // `i += k` summarizes to the same `i + k` value shape as the
        // spelled-out assignment.
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i < n {\n        use_i(i);\n        i += 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        assert_eq!(g.inductions[0].var, "i");
    }

    #[test]
    fn while_flipped_comparison_records_induction_bounds() {
        // `n > i` ≡ `i < n` (ascending); `0 < i` ≡ `i > 0`
        // (descending) — the variable may sit on either side.
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while n > i {\n        use_i(i);\n        i = i + 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert!(!ind.descending);
        assert!(!ind.inclusive);
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));

        let src = "fn f(n: i32) {\n    let mut i = n;\n    while 0 < i {\n        use_i(i);\n        i -= 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert!(ind.descending);
        assert!(matches!(ind.end, Some(Expr::Const(ConstValue::Int(0)))));
    }

    #[test]
    fn while_induction_rejects_unsafe_shapes() {
        // Nonlinear steps are out of scope for the affine model.
        let src = "fn f(n: i32) {\n    let mut i = 1;\n    while i < n {\n        use_i(i);\n        i *= 2;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        assert!(function_graphs(&f)[0].inductions.is_empty());

        // Bitwise compound ops carry no `Expr` value summary.
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i < n {\n        use_i(i);\n        i <<= 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        assert!(function_graphs(&f)[0].inductions.is_empty());

        // A use after the update could observe the post-increment
        // value — the [start, end) refinement would be unsound.
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i < n {\n        i = i + 1;\n        use_i(i);\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        assert!(function_graphs(&f)[0].inductions.is_empty());

        // Two updates in the region are not a single induction step.
        let src = "fn f(n: i32) {\n    let mut i = 0;\n    while i < n {\n        use_i(i);\n        i = i + 1;\n        i = i + 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        assert!(function_graphs(&f)[0].inductions.is_empty());

        // A descending condition paired with an *ascending* step
        // is not a coherent induction — `i` grows while `i > n`
        // stays true, so the recorded bounds would be unsound.
        let src = "fn f(n: i32) {\n    let mut i = 10;\n    while i > n {\n        use_i(i);\n        i = i + 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        assert!(function_graphs(&f)[0].inductions.is_empty());
    }

    #[test]
    fn while_descending_records_induction_bounds() {
        // `while i > n { i = i - 1 }` — descending toward `n`.
        let src = "fn f(n: i32) {\n    let mut i = 10;\n    while i > n {\n        use_i(i);\n        i = i - 1;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "i");
        assert!(ind.descending);
        assert!(!ind.inclusive);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(10)))));
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));
    }

    #[test]
    fn while_descending_compound_and_inclusive() {
        // `i -= k` lowers to the same `i - k` shape; `>=` marks the
        // end bound inclusive.
        let src = "fn f(n: i32) {\n    let mut i = 10;\n    while i >= n {\n        use_i(i);\n        i -= 2;\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.inductions.len(), 1);
        assert!(g.inductions[0].descending);
        assert!(g.inductions[0].inclusive);
    }

    #[test]
    fn for_loop_has_back_edge_and_pattern_def() {
        let f = parse("app/src/main.rs");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "main");
        // Find a block whose first statement defines `line` (the for pattern).
        let has_line_def = g.blocks.iter().any(|b| {
            b.statements
                .iter()
                .flat_map(|s| s.defs.iter())
                .any(|d| d.variable == "line")
        });
        assert!(has_line_def, "expected a `line` pattern definition");
        // Back edges exist: some block is a successor of a later block.
        let mut has_back_edge = false;
        for b in &g.blocks {
            for &s in &b.successors {
                if s <= b.id {
                    has_back_edge = true;
                }
            }
        }
        assert!(has_back_edge, "expected a loop back edge");
    }

    #[test]
    fn for_body_defs_reach_post_loop_code() {
        use strata_core::dataflow::dead_stores;

        let src = r#"
fn f(v: Vec<i32>) -> i32 {
    let mut x = 0;
    for i in v {
        x = i;
    }
    x
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The latch reaches the exit (iterator exhaustion), so the
        // in-loop `x = i` store is live for the post-loop `x` use.
        let dead = dead_stores(&g);
        assert!(
            !dead.iter().any(|d| d.variable == "x"),
            "unexpected dead stores: {dead:?}"
        );
    }

    #[test]
    fn uninitialized_let_emits_no_phantom_def() {
        use strata_core::dataflow::dead_stores;

        let src = r#"
fn f() -> i32 {
    let x;
    x = 1;
    x
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let dead = dead_stores(&g);
        assert!(
            !dead.iter().any(|d| d.variable == "x"),
            "unexpected dead stores: {dead:?}"
        );
    }

    /// `None`/`Some(_)`/`Option::*` right-hand sides record
    /// `DefValue::Variant` so the option-state analyses can track
    /// them (capability X12).
    #[test]
    fn option_variant_ctors_record_def_values() {
        let src = r#"
fn f() -> i32 {
    let a = None;
    let b = Some(1);
    let c = Option::None;
    let d = std::option::Option::Some(2);
    let e = compute();
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let def_of = |name: &str| -> Option<DefValue> {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == name)
                .and_then(|d| d.value.clone())
        };
        let variant = |enum_: &str, variant: &str| {
            Some(DefValue::Variant(VariantValue {
                enum_: enum_.to_string(),
                variant: variant.to_string(),
            }))
        };
        assert_eq!(def_of("a"), variant("Option", "None"));
        assert_eq!(def_of("b"), variant("Option", "Some"));
        assert_eq!(def_of("c"), variant("Option", "None"));
        assert_eq!(def_of("d"), variant("std::option::Option", "Some"));
        // Ordinary calls stay unmodeled.
        assert_eq!(def_of("e"), None);
    }

    /// `Ok(_)`/`Err(_)`/`Result::*` right-hand sides record
    /// `DefValue::Variant` for the `Result` enum so the result-state
    /// analyses can track them (capability X12 remainder).
    #[test]
    fn result_variant_ctors_record_def_values() {
        let src = r#"
fn f() -> i32 {
    let a = Ok(1);
    let b = Err("e");
    let c = Result::Ok(2);
    let d = std::result::Result::Err("x");
    let e = foo::Ok(3);
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let def_of = |name: &str| -> Option<DefValue> {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == name)
                .and_then(|d| d.value.clone())
        };
        let variant = |enum_: &str, variant: &str| {
            Some(DefValue::Variant(VariantValue {
                enum_: enum_.to_string(),
                variant: variant.to_string(),
            }))
        };
        assert_eq!(def_of("a"), variant("Result", "Ok"));
        assert_eq!(def_of("b"), variant("Result", "Err"));
        assert_eq!(def_of("c"), variant("Result", "Ok"));
        assert_eq!(def_of("d"), variant("std::result::Result", "Err"));
        // `foo::Ok` lacks a `Result` path segment — stays unmodeled.
        assert_eq!(def_of("e"), None);
    }

    /// Non-`Option`/`Result` variant spellings and other paths are
    /// not variant bindings.
    #[test]
    fn non_option_paths_stay_unmodeled() {
        let src = r#"
fn f() -> i32 {
    let a = my_mod::None;
    let b = foo::Some(1);
    let c = foo::Ok(1);
    let d = Bar::Err(1);
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        for name in ["a", "b", "c", "d"] {
            let v = g
                .blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == name)
                .and_then(|d| d.value.clone());
            assert!(
                !matches!(v, Some(DefValue::Variant(_))),
                "{name} unexpectedly recorded a variant: {v:?}"
            );
        }
    }

    /// `if let`/`while let`/`match` patterns pin the scrutinee's
    /// variant at arm/body block entries (capability X12 narrowing).
    #[test]
    fn variant_patterns_record_refinements() {
        let src = r#"
fn f(x: Option<i32>, r: Result<i32, i32>) -> i32 {
    if let Some(v) = x {
        let _ = v;
    }
    while let Ok(n) = r {
        let _ = n;
    }
    match x {
        None => 0,
        Some(v) => v,
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let mut got: Vec<(String, String, String)> = g
            .variant_refinements
            .iter()
            .map(|r| {
                (
                    r.variable.clone(),
                    r.variant.enum_.clone(),
                    r.variant.variant.clone(),
                )
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ("r".to_string(), "Result".to_string(), "Ok".to_string()),
                ("x".to_string(), "Option".to_string(), "None".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
            ]
        );
    }

    /// A catch-all `match` arm pins the complement variant when the
    /// preceding arms exclude exactly one variant (X12 negative
    /// narrowing); guarded, refutable-payload, fully-covered, and
    /// earlier-catch-all cases record nothing.
    #[test]
    fn match_catch_all_records_complement_refinements() {
        let src = r#"
fn f(x: Option<i32>, y: Option<i32>, z: Result<i32, i32>) -> i32 {
    match x {
        Some(v) => v,
        _ => 0,
    }
    match y {
        Some(v) if v > 0 => v,
        _ => 0,
    }
    match z {
        Ok(v) => v,
        Err(e) => e,
        _ => 0,
    }
    match x {
        _ => 0,
        Some(v) => v,
    }
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let mut got: Vec<(String, String, String)> = g
            .variant_refinements
            .iter()
            .map(|r| {
                (
                    r.variable.clone(),
                    r.variant.enum_.clone(),
                    r.variant.variant.clone(),
                )
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ("x".to_string(), "Option".to_string(), "None".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
                ("y".to_string(), "Option".to_string(), "Some".to_string()),
                ("z".to_string(), "Result".to_string(), "Err".to_string()),
                ("z".to_string(), "Result".to_string(), "Ok".to_string()),
            ]
        );
    }

    /// AUDIT-FE-003: a preceding unit-variant arm (`None`) covers its
    /// whole variant, so `Some` + `None` + catch-all excludes both —
    /// the catch-all records nothing. With only `None` preceding, the
    /// catch-all pins the `Some` complement.
    #[test]
    fn match_catch_all_counts_unit_variant_exclusions() {
        let src = r#"
fn f(x: Option<i32>) -> i32 {
    match x {
        Some(v) => v,
        None => 0,
        _ => x.unwrap(),
    }
}
fn g(x: Option<i32>) -> i32 {
    match x {
        None => 0,
        _ => x.unwrap(),
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let mut got: Vec<(String, String)> = graphs
            .iter()
            .flat_map(|g| {
                g.variant_refinements
                    .iter()
                    .map(|r| (r.variable.clone(), r.variant.variant.clone()))
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                // f: `Some` arm pins Some, `None` arm pins None; the
                // catch-all is unreachable for Option — no pin.
                // g: `None` arm pins None; the catch-all pins Some.
                ("x".to_string(), "None".to_string()),
                ("x".to_string(), "None".to_string()),
                ("x".to_string(), "Some".to_string()),
                ("x".to_string(), "Some".to_string()),
            ]
        );
    }

    /// `if let .. else` pins the complement variant on the else
    /// entry and `let .. else` pins the matched variant on the
    /// continuation — both only for payload-total patterns on
    /// two-variant enums (X12 negative/let-else narrowing).
    #[test]
    fn else_branch_and_let_else_record_refinements() {
        let src = r#"
fn f(x: Option<i32>, r: Result<i32, i32>) -> i32 {
    if let Some(v) = x {
        let _ = v;
    } else {
        let _ = x;
    }
    if let Some(5) = x {
    } else {
    }
    if let Some(v) = x && let Ok(n) = r {
        let _ = v;
        let _ = n;
    } else {
    }
    let Ok(n) = r else { return 0 };
    let _ = n;
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let mut got: Vec<(String, String, String)> = g
            .variant_refinements
            .iter()
            .map(|r| {
                (
                    r.variable.clone(),
                    r.variant.enum_.clone(),
                    r.variant.variant.clone(),
                )
            })
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                // `let Ok(n) = r else` — the continuation pins `Ok`;
                // the `let_chain` then-branch pins `Ok` too.
                ("r".to_string(), "Result".to_string(), "Ok".to_string()),
                ("r".to_string(), "Result".to_string(), "Ok".to_string()),
                // `if let Some = x .. else` — then pins `Some`, the
                // dedicated else entry pins the `None` complement.
                ("x".to_string(), "Option".to_string(), "None".to_string()),
                // `Some` then-pins: the `if let .. else`, the
                // payload-refutable `Some(5)` (else records nothing),
                // and the `let_chain` then-branch.
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
                ("x".to_string(), "Option".to_string(), "Some".to_string()),
            ]
        );
    }

    /// Or-patterns whose alternatives all pin the same variant record
    /// the pin (`Some(a) | Some(b)` → `Some`, `None | Option::None`
    /// → `None`); mixed or-patterns (`Some(_) | None`) pin nothing.
    /// A payload-total same-variant or-arm also excludes its variant
    /// for catch-all complement reasoning (X12 or-pattern slice).
    #[test]
    fn or_pattern_same_variant_pins_and_excludes() {
        use strata_core::dataflow::error_path_analysis;

        let src = r#"
fn f(x: Option<i32>) -> i32 {
    match x {
        Some(a) | Some(b) => x.unwrap(),
        None => 0,
    }
}
fn g(x: Option<i32>) -> i32 {
    match x {
        Some(a) | Some(b) => 0,
        _ => x.unwrap(),
    }
}
fn h(x: Option<i32>) -> i32 {
    match x {
        Some(_) | None => 0,
        _ => x.unwrap(),
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);

        // f: the or-arm pins `Some`, so `x.unwrap()` is proven safe.
        let gf = graph_for(&graphs, "f");
        assert!(
            gf.variant_refinements
                .iter()
                .any(|r| r.variable == "x" && r.variant.variant == "Some"),
            "refinements: {:?}",
            gf.variant_refinements
        );
        assert!(
            error_path_analysis(gf).is_empty(),
            "same-variant or-arm must pin Some and suppress unwrap"
        );

        // g: the payload-total or-arm excludes `Some`, so the
        // catch-all pins `None` — `x.unwrap()` there is unsafe and
        // still reports.
        let gg = graph_for(&graphs, "g");
        assert!(
            gg.variant_refinements
                .iter()
                .any(|r| r.variable == "x" && r.variant.variant == "None"),
            "refinements: {:?}",
            gg.variant_refinements
        );
        assert_eq!(
            error_path_analysis(gg).len(),
            1,
            "unwrap on proven-None catch-all must report"
        );

        // h: mixed or-pattern pins nothing; the trailing `_` arm is
        // unreachable for Option but records no refinement, so
        // `x.unwrap()` stays unproven and reports.
        let gh = graph_for(&graphs, "h");
        assert!(
            !error_path_analysis(gh).is_empty(),
            "mixed or-pattern must not pin"
        );
    }

    /// Non-identifier scrutinees and non-tracked patterns record no
    /// refinements.
    #[test]
    fn untracked_scrutinee_and_pattern_record_no_refinements() {
        let src = r#"
fn f(x: Option<i32>) -> i32 {
    match compute() {
        Some(v) => v,
        None => 0,
    }
    if let Foo::Bar = x {}
    let _ = x;
    0
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert!(g.variant_refinements.is_empty());
    }

    /// Statements after `return` lower into unreachable orphan blocks
    /// so `unreachable-blocks` reports post-terminator dead code.
    #[test]
    fn dead_code_after_return_is_unreachable_block() {
        use strata_core::dataflow::unreachable_blocks;

        let src = "fn f() -> i32 {\n    return 1;\n    let dead_var = 2;\n    dead_var\n}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let results = unreachable_blocks(&g);
        assert_eq!(results.len(), 1, "results: {results:?}");
        assert!(results[0].variables.iter().any(|v| v == "dead_var"));
    }

    /// `let x;` deferred initialization: a read before the first
    /// assignment is a definite uninitialized use.
    #[test]
    fn uninitialized_use_before_assignment_is_definite() {
        use strata_core::dataflow::uninitialized_uses;

        let src = r#"
fn f() -> i32 {
    let x;
    let y = x;
    x = 1;
    y
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let results = uninitialized_uses(&g);
        assert_eq!(results.len(), 1, "results: {results:?}");
        assert_eq!(results[0].variable, "x");
        assert!(results[0].definite);
    }

    #[test]
    fn if_let_binds_pattern_in_then_branch() {
        let f = parse("app/src/main.rs");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "main");
        // `json` is bound by `if let Some(json) = ...` — it must be
        // defined in some block and used inside the then branch.
        let json_defs: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "json")
            .collect();
        assert_eq!(json_defs.len(), 1);
    }

    #[test]
    fn enum_variant_patterns_do_not_bind_names() {
        let src = r#"
fn f(x: Option<i32>) {
    if let None = x {}
    match x {
        Some(v) => { let _ = v; }
        None => {}
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let defs = all_defs(&g);
        assert!(defs.contains(&"v"), "missing def v: {defs:?}");
        assert!(!defs.contains(&"None"), "None must not bind: {defs:?}");
        assert!(!defs.contains(&"Some"), "Some must not bind: {defs:?}");
    }

    #[test]
    fn reaching_defs_on_fixture_main() {
        use strata_core::dataflow::reaching_definitions;

        let f = parse("app/src/main.rs");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "main");
        let results = reaching_definitions(g);

        // `line` is used twice: `let line = line?` (row 12) and
        // `transform_record(&line)` (row 13).
        let line_uses: Vec<_> = results.iter().filter(|r| r.variable == "line").collect();
        assert_eq!(line_uses.len(), 2, "expected two uses of `line`");

        // The `line?` RHS use reaches the for-pattern definition.
        let rhs = line_uses
            .iter()
            .find(|r| r.use_pos.row == 12)
            .expect("use in `let line = line?`");
        assert!(
            rhs.reaching.iter().any(|d| d.pos.row == 11),
            "for-pattern def should reach `line?` use: {:?}",
            rhs.reaching
        );

        // The `&line` argument reaches only the `let line` definition,
        // which kills the pattern definition.
        let arg = line_uses
            .iter()
            .find(|r| r.use_pos.row == 13)
            .expect("use in `transform_record(&line)`");
        assert_eq!(arg.reaching.len(), 1);
        assert_eq!(arg.reaching[0].pos.row, 12);
    }

    #[test]
    fn destructuring_assignment_binds_leaf_identifiers() {
        let src = r#"
fn f() {
    let t = (1, (2, 3));
    let s = S { f: 0 };
    (a, (b, _)) = t;
    (s.f, c) = t;
    a + b + c;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let entry = &g.blocks[g.entry];
        let defs: Vec<&str> = entry
            .statements
            .iter()
            .flat_map(|s| s.defs.iter().map(|d| d.variable.as_str()))
            .collect();
        assert!(defs.contains(&"t"));
        assert!(defs.contains(&"a"), "defs: {defs:?}");
        assert!(defs.contains(&"b"), "defs: {defs:?}");
        assert!(defs.contains(&"c"), "defs: {defs:?}");
        assert!(!defs.contains(&"_"));
        // `s.f` is a place expression: `s` is a use, `f` is not bound.
        let uses: Vec<&str> = entry
            .statements
            .iter()
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(uses.contains(&"s"), "uses: {uses:?}");
        assert!(!uses.contains(&"f"), "uses: {uses:?}");
    }

    #[test]
    fn method_calls_exclude_field_names() {
        let src = "fn f() { let x = make(); x.lock().read(); }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(uses.contains(&"make"));
        assert!(uses.contains(&"x"));
        assert!(!uses.contains(&"lock"));
        assert!(!uses.contains(&"read"));
    }

    #[test]
    fn path_heads_count_as_uses() {
        let src =
            "fn f() { HashMap::new(); calls::store_edges(); module::local(); self::other(); }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(uses.contains(&"HashMap"), "uses: {uses:?}");
        assert!(uses.contains(&"calls"), "uses: {uses:?}");
        assert!(uses.contains(&"module"), "uses: {uses:?}");
        assert!(!uses.contains(&"new"), "uses: {uses:?}");
        assert!(!uses.contains(&"store_edges"), "uses: {uses:?}");
        assert!(!uses.contains(&"local"), "uses: {uses:?}");
        assert!(!uses.contains(&"other"), "uses: {uses:?}");
        assert!(!uses.contains(&"self"), "uses: {uses:?}");
    }

    #[test]
    fn pattern_paths_and_constructors_count_as_uses() {
        let src = r#"
fn f(x: Fact, y: Opt) {
    if let Fact::CallEdge = x {}
    match y {
        SK::Function => {}
        Wrap(inner) => { let _ = inner; }
        _ => {}
    }
    let Pair { a, .. } = y;
    let _ = a;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        for name in ["Fact", "SK", "Wrap", "Pair"] {
            assert!(uses.contains(&name), "missing use {name}: {uses:?}");
        }
        assert!(!uses.contains(&"CallEdge"), "uses: {uses:?}");
        assert!(!uses.contains(&"Function"), "uses: {uses:?}");
    }

    #[test]
    fn macro_token_tree_keyword_names_count_as_uses() {
        // `gen` is a reserved keyword in edition 2024, so tree-sitter
        // emits it as an anonymous token inside macro token trees even
        // though earlier editions allow it as a variable name.
        let src = r#"
fn f() {
    let gen = || 1;
    assert!(gen() > 0);
    let v = vec![gen()];
    m!(gen!(x), plain(y));
    let _ = (v, y);
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(uses.contains(&"gen"), "uses: {uses:?}");
        assert!(uses.contains(&"plain"), "uses: {uses:?}");
        assert!(uses.contains(&"y"), "uses: {uses:?}");
        // `x` is the inner macro's argument — still a use.
        assert!(uses.contains(&"x"), "uses: {uses:?}");
    }

    #[test]
    fn let_else_models_else_as_diverging_branch() {
        let src = r#"
fn f(o: Option<i32>, fallback: i32) -> i32 {
    let Some(x) = o else {
        return fallback;
    };
    x + 1
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(uses.contains(&"o"), "uses: {uses:?}");
        assert!(uses.contains(&"fallback"), "uses: {uses:?}");
        assert!(uses.contains(&"x"), "uses: {uses:?}");
        // `x` is bound on the continuation path.
        assert!(g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .any(|d| d.variable == "x"));
        // The else branch must diverge: the block using `fallback`
        // has no successors.
        let else_block = g
            .blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .flat_map(|s| s.uses.iter())
                    .any(|u| u.variable == "fallback")
            })
            .expect("else branch should contain the `fallback` use");
        assert!(
            else_block.successors.is_empty(),
            "let-else branch must not fall through"
        );
    }

    #[test]
    fn format_string_captures_are_uses() {
        let src = r#"
fn f() {
    let name = "x";
    let count = 1;
    let width = 8;
    println!("{name} has {count} items");
    let s = format!("{name:>width$}");
    println!("{{literal}} and {count}");
    let lit = "{not_a_use}";
    vec!["{also_not}"];
    panic!("{}", missing);
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<(String, usize)> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| {
                s.uses
                    .iter()
                    .map(|u| (u.variable.clone(), u.pos.row))
                    .collect::<Vec<_>>()
            })
            .collect();
        let names: Vec<&str> = uses.iter().map(|(v, _)| v.as_str()).collect();
        for v in ["name", "count", "width", "missing"] {
            assert!(names.contains(&v), "missing use {v}: {names:?}");
        }
        for v in ["not_a_use", "also_not", "literal"] {
            assert!(!names.contains(&v), "unexpected use {v}: {names:?}");
        }
        // The `{count}` capture sits on the `println!` line (row 5).
        assert!(
            uses.iter().any(|(v, r)| v == "count" && *r == 5),
            "uses: {uses:?}"
        );
        // `{name:>width$}` captures `width` as a width argument.
        assert!(uses.iter().any(|(v, r)| v == "width" && *r == 6));
    }

    /// Reaching definitions at the use of `var` on `use_row`: the rows
    /// of the definitions that may reach it.
    fn reaching_rows(g: &FunctionGraph, var: &str, use_row: usize) -> Vec<usize> {
        use strata_core::dataflow::reaching_definitions;
        reaching_definitions(g)
            .into_iter()
            .find(|r| r.variable == var && r.use_pos.row == use_row)
            .unwrap_or_else(|| panic!("no reaching-definitions result for {var} at row {use_row}"))
            .reaching
            .iter()
            .map(|d| d.pos.row)
            .collect()
    }

    #[test]
    fn labeled_break_exits_enclosing_loop() {
        let src = r#"
fn f() {
    let mut x = 0;
    'outer: loop {
        loop {
            x = 1;
            break 'outer;
        }
        x = 2;
    }
    let y = x;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // `break 'outer` exits both loops, so only the `x = 1` def
        // (row 5) reaches `let y = x` (row 10); `x = 2` (row 8) is
        // unreachable and `let mut x` (row 2) is killed. With
        // nearest-loop semantics the outer loop never exits and the
        // use has no result at all.
        assert_eq!(reaching_rows(&g, "x", 10), vec![5]);
    }

    #[test]
    fn labeled_continue_targets_labeled_loop() {
        let src = r#"
fn f() {
    let mut i = 0;
    'outer: while i < 3 {
        i += 1;
        loop {
            continue 'outer;
        }
        i = 99;
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The `i < 3` condition use is at row 3; its block is the
        // labeled loop's continue target. A reachable block with no
        // uses or defs (the inner loop body, which holds only the
        // `continue 'outer` jump) must edge to it — the unreachable
        // inner-loop exit also edges there but has no predecessors.
        let cond_block = g
            .blocks
            .iter()
            .position(|b| {
                b.statements
                    .iter()
                    .flat_map(|s| s.uses.iter())
                    .any(|u| u.variable == "i" && u.pos.row == 3)
            })
            .expect("no block evaluates `i < 3`");
        assert!(g.blocks.iter().any(|b| {
            b.statements
                .iter()
                .all(|s| s.uses.is_empty() && s.defs.is_empty())
                && b.successors.contains(&cond_block)
                && g.blocks.iter().any(|p| p.successors.contains(&b.id))
        }));
    }

    #[test]
    fn label_identifiers_are_not_uses() {
        let src = r#"
fn f() {
    'a: loop {
        break 'a;
    }
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        assert!(!uses.contains(&"a"), "label leaked as use: {uses:?}");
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
    fn closure_gets_own_graph() {
        let src = r#"
fn f() {
    let g = |x: i32, y| {
        let z = x + y;
        z
    };
    g(1, 2);
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<closure@"))
            .expect("closure graph");
        // `x`/`y` are entry defs; `z` is defined then used.
        let defs = all_defs(lit);
        assert!(defs.contains(&"x"), "missing def x: {defs:?}");
        assert!(defs.contains(&"y"), "missing def y: {defs:?}");
        assert!(defs.contains(&"z"), "missing def z: {defs:?}");
        let uses = all_uses(lit);
        assert!(uses.contains(&"x") && uses.contains(&"y") && uses.contains(&"z"));
        // The closure interior is not part of `f`: `z` is not a def of f.
        let f_graph = graph_for(&graphs, "f");
        assert!(!all_defs(f_graph).contains(&"z"));
        assert!(!all_uses(f_graph).contains(&"z"));
    }

    #[test]
    fn closure_expression_body_and_move() {
        let src = r#"
fn f() {
    let a = move |v| v * 2;
    let b = |w| w + 1;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 3);
        let lits: Vec<_> = graphs
            .iter()
            .filter(|g| g.name.starts_with("<closure@"))
            .collect();
        assert_eq!(lits.len(), 2);
        // Expression bodies contribute uses; params are defs.
        for lit in lits {
            let defs = all_defs(lit);
            assert_eq!(defs.len(), 1, "expected one param def: {defs:?}");
        }
    }

    #[test]
    fn nested_closures_get_separate_graphs() {
        let src = r#"
fn f() {
    let outer = |a| {
        let inner = |b| a + b;
        inner(1)
    };
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 3);
        let names: std::collections::HashSet<_> = graphs.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names.len(), 3, "graph names must be unique");
        // `b` is a def of the inner closure only; `a` is a use there.
        let inner = graphs
            .iter()
            .find(|g| all_defs(g).contains(&"b"))
            .expect("inner closure graph");
        assert!(inner.name.starts_with("<closure@"));
        assert!(all_uses(inner).contains(&"a"));
    }

    #[test]
    fn async_block_gets_own_graph() {
        let src = r#"
fn f() {
    let fut = async move {
        let z = g(1);
        z
    };
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<async@"))
            .expect("async block graph");
        let defs = all_defs(lit);
        assert!(defs.contains(&"z"), "missing def z: {defs:?}");
        let uses = all_uses(lit);
        assert!(uses.contains(&"g"), "missing use g: {uses:?}");
        assert!(uses.contains(&"z"));
        // The async interior is not part of `f`: `z` is not a def/use
        // of the enclosing function, but the captured `g` call is.
        let f_graph = graph_for(&graphs, "f");
        assert!(!all_defs(f_graph).contains(&"z"));
        assert!(!all_uses(f_graph).contains(&"z"));
        assert!(all_uses(f_graph).contains(&"g"));
    }

    #[test]
    fn closure_captures_are_uses_of_enclosing_function() {
        let src = r#"
fn f() {
    let x = 1;
    let g = move || x + 1;
    let h = |y| y * 2;
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let f_graph = graph_for(&graphs, "f");
        let uses = all_uses(f_graph);
        assert!(uses.contains(&"x"), "missing capture use x: {uses:?}");
        assert!(
            !uses.contains(&"y"),
            "closure param y must not leak into f: {uses:?}"
        );
    }

    #[test]
    fn try_inside_async_block_splits_only_the_async_graph() {
        let src = r#"
fn f() {
    let fut = async {
        let x = maybe()?;
        x
    };
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        // `f` has no `?` of its own: single block, no dead-end exit.
        let f_graph = graph_for(&graphs, "f");
        assert!(dead_end_blocks(f_graph).is_empty());
        // The async graph splits at its `?`.
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<async@"))
            .expect("async block graph");
        assert!(!dead_end_blocks(lit).is_empty());
    }

    /// Dead-end successors of `pre` (no statements, no successors) —
    /// the `?` exit edge is the dead-end successor of the split block.
    /// The success continuation may itself end dead (e.g. tail
    /// position), so tests pick sources where it does not.
    fn dead_end_succs(g: &FunctionGraph, pre: &BasicBlock) -> Vec<usize> {
        pre.successors
            .iter()
            .copied()
            .filter(|s| {
                let b = &g.blocks[*s];
                b.statements.is_empty() && b.successors.is_empty()
            })
            .collect()
    }

    /// All dead-end blocks (no statements, no successors).
    fn dead_end_blocks(g: &FunctionGraph) -> Vec<usize> {
        g.blocks
            .iter()
            .filter(|b| b.statements.is_empty() && b.successors.is_empty())
            .map(|b| b.id)
            .collect()
    }

    fn block_with_use<'a>(g: &'a FunctionGraph, var: &str) -> &'a BasicBlock {
        g.blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .any(|s| s.uses.iter().any(|u| u.variable == var))
            })
            .unwrap_or_else(|| panic!("no block uses {var}"))
    }

    #[test]
    fn try_operator_splits_let_to_shared_exit() {
        let src = "fn f() -> Option<i32> {\n    let x = foo()?;\n    bar(x)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.blocks.len(), 3);

        // The `foo` use block splits: one edge to the dead-end exit
        // block, one to the continuation holding `x`'s def.
        let pre = block_with_use(&g, "foo");
        assert_eq!(pre.successors.len(), 2);
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1, "expected one exit edge");
        let cont = pre
            .successors
            .iter()
            .copied()
            .find(|s| *s != exits[0])
            .unwrap();
        let cont_block = &g.blocks[cont];
        assert!(
            cont_block
                .statements
                .iter()
                .any(|s| s.defs.iter().any(|d| d.variable == "x")),
            "x def must land on the success continuation"
        );
        // `bar(x)` uses see the continuation: x's use sits in it.
        assert!(cont_block
            .statements
            .iter()
            .any(|s| s.uses.iter().any(|u| u.variable == "x")));
    }

    #[test]
    fn try_operator_records_error_edge() {
        let src = "fn f() -> Option<i32> {\n    let x = foo()?;\n    bar(x)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        let pre = block_with_use(&g, "foo");
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1);
        assert_eq!(
            g.error_edges,
            vec![ErrorEdge {
                from: pre.id,
                to: exits[0],
                panic_calls: None
            }],
            "the `?` failure edge must be recorded as an error edge"
        );
        // The shared `?`/panic exit block is a propagation exit (X9).
        assert_eq!(
            g.propagation_exits,
            std::collections::BTreeSet::from([exits[0]])
        );
    }

    #[test]
    fn no_try_means_no_error_edges() {
        let src = "fn f() -> i32 {\n    let x = foo();\n    bar(x)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(g.error_edges.is_empty());
    }

    /// `panic!`/`todo!`/`unimplemented!`/`unreachable!` never return:
    /// the live path edges to the shared dead-end exit block as an
    /// error edge and the path dies (X9 producers).
    #[test]
    fn diverging_macros_record_error_edges() {
        let src = "fn f() {\n    g();\n    panic!(\"x\");\n    h();\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.error_edges.len(), 1, "edges: {:?}", g.error_edges);
        let to = g.error_edges[0].to;
        assert!(
            g.blocks[to].successors.is_empty(),
            "the panic edge must target a dead-end block"
        );
        // `h()` still lowers (into an unreachable orphan block) so
        // post-terminator dead code stays visible.
        assert!(g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .any(|u| u.variable == "h"));
    }

    /// `assert!`-family macros panic only conditionally: they record
    /// may-panic error edges (X9) but do not kill the path — `g()`
    /// after `assert!(x)` stays reachable, unlike `panic!`.
    #[test]
    fn conditional_panics_record_error_edges_but_continue() {
        let src = "fn f(x: bool) {\n    assert!(x);\n    debug_assert_eq!(x, true);\n    g();\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(!g.error_edges.is_empty(), "edges: {:?}", g.error_edges);
        for e in &g.error_edges {
            assert!(
                g.blocks[e.to].successors.is_empty(),
                "panic-macro edge must target a dead-end block"
            );
        }
        // The success path continues: `g` is still reachable from
        // the entry block.
        let g_block = block_with_use(&g, "g");
        let mut stack = vec![g.entry];
        let mut seen = false;
        while let Some(b) = stack.pop() {
            if b == g_block.id {
                seen = true;
                break;
            }
            stack.extend(g.blocks[b].successors.iter().copied());
        }
        assert!(seen, "post-assert code must stay reachable");
    }

    /// `.unwrap()`/`.expect()`/`.unwrap_err()`/`.expect_err()` may
    /// panic: each records an error edge to the shared exit block
    /// while the success path continues (X9 may-panic producers).
    /// Closures are separate graphs and record nothing here.
    #[test]
    fn panic_methods_record_error_edges() {
        let src = "fn f(x: Option<i32>, r: Result<i32, i32>) -> i32 {\n    let a = x.unwrap();\n    let b = r.expect(\"e\");\n    let c = x.unwrap_err();\n    let d = r.expect_err(\"e\");\n    if a > 0 {\n        b\n    } else {\n        c + d\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // Four panic-method sites but one block-granular edge record
        // per emitting block: the lets share a continuation chain so
        // edges may come from several blocks — assert >= 1 and all
        // targets are the dead-end exit.
        assert!(!g.error_edges.is_empty(), "edges: {:?}", g.error_edges);
        for e in &g.error_edges {
            assert!(
                g.blocks[e.to].successors.is_empty(),
                "panic-method edge must target a dead-end block"
            );
        }
        // Non-panic methods and closures record nothing extra.
        let src2 = "fn f() {\n    let g = || x.unwrap();\n    h();\n}";
        let f2 = RustFile::parse_str(PathBuf::from("t2.rs"), src2.to_string());
        let graphs2 = function_graphs(&f2);
        let outer = graph_for(&graphs2, "f");
        // `f` itself contains no direct unwrap call — only the
        // closure does, in its own graph.
        assert!(
            outer.error_edges.is_empty(),
            "edges: {:?}",
            outer.error_edges
        );
        let clo = graphs2.iter().find(|g| g.name.contains("closure"));
        if let Some(g) = clo {
            assert_eq!(g.error_edges.len(), 1, "edges: {:?}", g.error_edges);
        }
    }

    /// Panic-method edges record their call sites on
    /// [`ErrorEdge::panic_calls`], and `error_path_analysis`
    /// suppresses an edge whose calls are all proven safe by variant
    /// state (X9 suppression slice): `unwrap` inside a `Some`/`Ok`
    /// arm is safe, inside a `None`/`Err` arm it is not.
    #[test]
    fn panic_edges_record_calls_and_suppress_safe() {
        use strata_core::dataflow::{error_path_analysis, PanicCall};

        let safe = "fn f(x: Option<i32>) -> i32 {\n    match x {\n        Some(_) => x.unwrap(),\n        None => 0,\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), safe.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(
            g.error_edges.iter().all(|e| e.panic_calls.is_some()),
            "edges: {:?}",
            g.error_edges
        );
        let calls: Vec<&PanicCall> = g
            .error_edges
            .iter()
            .flat_map(|e| e.panic_calls.iter().flatten())
            .collect();
        assert!(
            calls
                .iter()
                .any(|c| c.method == "unwrap" && c.receiver.as_deref() == Some("x")),
            "calls: {:?}",
            calls
        );
        assert!(
            error_path_analysis(&g).is_empty(),
            "proven-Some unwrap must be suppressed"
        );

        let unsafe_src = "fn f(x: Option<i32>) -> i32 {\n    match x {\n        None => x.unwrap(),\n        Some(_) => 0,\n    }\n}";
        let f2 = RustFile::parse_str(PathBuf::from("t2.rs"), unsafe_src.to_string());
        let g2 = function_graphs(&f2).remove(0);
        assert_eq!(
            error_path_analysis(&g2).len(),
            1,
            "unwrap on a proven-None receiver must still report"
        );

        // `unwrap_err` is safe on the *other* variant.
        let err_safe = "fn f(x: Option<i32>) -> i32 {\n    match x {\n        None => x.unwrap_err(),\n        Some(_) => 0,\n    }\n}";
        let f3 = RustFile::parse_str(PathBuf::from("t3.rs"), err_safe.to_string());
        let g3 = function_graphs(&f3).remove(0);
        assert!(
            error_path_analysis(&g3).is_empty(),
            "proven-None unwrap_err must be suppressed"
        );
    }

    /// `PanicCall::pos` enables statement-level suppression: a
    /// same-block `let x = Some(..)` before `x.unwrap()` proves the
    /// receiver safe, while `let x = None` or a later reassignment
    /// does not (X9 statement-level variant envs).
    #[test]
    fn panic_edges_suppress_same_block_variant_defs() {
        use strata_core::dataflow::error_path_analysis;

        let safe = "fn f() -> i32 {\n    let x = Some(3);\n    x.unwrap()\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), safe.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(
            error_path_analysis(&g).is_empty(),
            "same-block Some def must suppress the unwrap edge"
        );

        let unsafe_src = "fn f() -> i32 {\n    let x = None;\n    x.unwrap()\n}";
        let f2 = RustFile::parse_str(PathBuf::from("t2.rs"), unsafe_src.to_string());
        let g2 = function_graphs(&f2).remove(0);
        assert_eq!(
            error_path_analysis(&g2).len(),
            1,
            "same-block None def must still report"
        );

        let reassigned =
            "fn f() -> i32 {\n    let mut x = Some(3);\n    x = None;\n    x.unwrap()\n}";
        let f3 = RustFile::parse_str(PathBuf::from("t3.rs"), reassigned.to_string());
        let g3 = function_graphs(&f3).remove(0);
        assert_eq!(
            error_path_analysis(&g3).len(),
            1,
            "reassignment to None before unwrap must still report"
        );
    }

    /// Panic-method calls inside macro token trees (`println!("{}",
    /// x.unwrap())`) are flat tokens, not `call_expression`s — they
    /// still record panic edges with receiver provenance so variant
    /// suppression applies (X9 token-tree slice).
    #[test]
    fn panic_methods_in_macro_token_trees_record_edges() {
        use strata_core::dataflow::error_path_analysis;

        let src = "fn f(x: Option<i32>) {\n    match x {\n        Some(_) => println!(\"{:?}\", x.unwrap()),\n        None => {}\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(
            g.error_edges
                .iter()
                .any(|e| e.panic_calls.as_ref().is_some_and(|c| !c.is_empty())),
            "edges: {:?}",
            g.error_edges
        );
        assert!(
            error_path_analysis(&g).is_empty(),
            "proven-Some unwrap inside a macro must be suppressed"
        );

        // Field receivers (`self.x.unwrap()`) are not nameable
        // variables — the edge stays unsuppressible.
        let field = "struct S { x: Option<i32> }\nimpl S {\n    fn f(&self) {\n        println!(\"{:?}\", self.x.unwrap());\n    }\n}";
        let f2 = RustFile::parse_str(PathBuf::from("t2.rs"), field.to_string());
        let graphs = function_graphs(&f2);
        let g2 = graphs.iter().find(|g| g.name.contains("f")).unwrap();
        assert_eq!(
            error_path_analysis(g2).len(),
            1,
            "field-receiver unwrap must still report"
        );

        // Chained receivers (`x.unwrap().unwrap()`) record the inner
        // call with an unnameable receiver — a proven-safe outer
        // `x` must not suppress the edge (AUDIT-DF-011).
        let chained = "fn f(x: Option<Option<i32>>) {\n    match x {\n        Some(_) => println!(\"{:?}\", x.unwrap().unwrap()),\n        None => {}\n    }\n}";
        let f3 = RustFile::parse_str(PathBuf::from("t3.rs"), chained.to_string());
        let g3 = function_graphs(&f3).remove(0);
        assert_eq!(
            error_path_analysis(&g3).len(),
            1,
            "chained unwrap must stay unsuppressible"
        );
    }

    #[test]
    fn try_in_if_condition_branches_from_continuation() {
        let src = "fn f() -> Option<()> {\n    if ready()? {\n        work()\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        let pre = block_with_use(&g, "ready");
        assert_eq!(pre.successors.len(), 2, "condition splits at `?`");
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1);
        let exit = exits[0];

        // The `work` call is only reachable via the success
        // continuation, never via the exit block.
        let work_block = block_with_use(&g, "work");
        let mut stack = pre.successors.clone();
        let mut seen_exit = false;
        let mut reaches_work = false;
        while let Some(b) = stack.pop() {
            if b == exit {
                seen_exit = true;
                continue;
            }
            if b == work_block.id {
                reaches_work = true;
            }
            stack.extend(g.blocks[b].successors.iter().copied());
        }
        assert!(seen_exit && reaches_work);
    }

    #[test]
    fn try_in_match_scrutinee_splits_before_arms() {
        let src = "fn f() -> Option<i32> {\n    match foo()? {\n        Some(v) => v,\n        None => 0,\n    }\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        let pre = block_with_use(&g, "foo");
        assert_eq!(pre.successors.len(), 2);
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1);
        let cont = pre
            .successors
            .iter()
            .copied()
            .find(|s| *s != exits[0])
            .unwrap();
        // Both match arms are successors of the continuation.
        assert_eq!(g.blocks[cont].successors.len(), 2);
    }

    #[test]
    fn try_sites_share_one_exit_block() {
        let src =
            "fn f() -> Option<i32> {\n    let a = foo()?;\n    let b = bar()?;\n    baz(a, b)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert_eq!(g.blocks.len(), 4);

        // Both `?` splits target the same dead-end exit block.
        let exits = dead_end_blocks(&g);
        assert_eq!(exits.len(), 1, "one shared exit block per graph");
        let preds: Vec<usize> = g
            .blocks
            .iter()
            .filter(|b| b.successors.contains(&exits[0]))
            .map(|b| b.id)
            .collect();
        assert_eq!(preds.len(), 2, "both `?` sites edge to the exit");
    }

    #[test]
    fn try_inside_closure_splits_only_the_closure_graph() {
        let src = "fn f() {\n    let g = || {\n        let y = foo()?;\n        y\n    };\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);

        // The enclosing function sees no `?`: `contains_try` does not
        // descend into the closure, so `f` stays a single block.
        let outer = graph_for(&graphs, "f");
        assert_eq!(outer.blocks.len(), 1);
        assert!(dead_end_blocks(outer).is_empty());

        // The closure's own graph splits at its `?`.
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<closure@"))
            .expect("closure graph");
        let pre = block_with_use(lit, "foo");
        assert_eq!(pre.successors.len(), 2);
        assert_eq!(dead_end_succs(lit, pre).len(), 1);
    }

    #[test]
    fn try_in_return_operand_edges_failure_to_exit() {
        let src = "fn f(opt: Option<i32>) -> Option<i32> {\n    return opt?;\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        // The `?` failure edges to the shared dead-end exit; the
        // success continuation then dies with the return (it is
        // itself a dead-end, so the split shows two dead successors).
        let pre = block_with_use(&g, "opt");
        assert_eq!(pre.successors.len(), 2);
        assert!(pre.successors.iter().any(|s| {
            let b = &g.blocks[*s];
            b.statements.is_empty() && b.successors.is_empty()
        }));
    }

    #[test]
    fn try_in_break_operand_only_success_reaches_loop_target() {
        let src = "fn f(opt: Option<i32>) -> Option<i32> {\n    let mut i = 0;\n    loop {\n        i += 1;\n        if i > 10 { break opt?; }\n    }\n    Some(i)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        // `opt?` splits: the failure edge reaches the shared exit
        // block, and only the success continuation edges to the loop
        // exit — the `?` early return does not continue the loop.
        let pre = block_with_use(&g, "opt");
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1);
        let cont = pre
            .successors
            .iter()
            .copied()
            .find(|s| *s != exits[0])
            .expect("success continuation");
        // The continuation reaches the post-loop block holding
        // `Some(i)`.
        let post_loop = block_with_use(&g, "Some").id;
        assert!(
            g.blocks[cont].successors.contains(&post_loop)
                || g.blocks[cont]
                    .successors
                    .iter()
                    .any(|s| g.blocks[*s].successors.contains(&post_loop)),
            "continuation should reach the loop exit"
        );
    }

    #[test]
    fn try_operator_inside_macro_token_tree_splits() {
        let src = "fn f() -> Option<i32> {\n    let x = foo!(bar()?);\n    baz(x)\n}";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        // `?` inside the token tree is an unparsed `"?"` token; it
        // still splits the path like a parsed `try_expression`.
        let pre = block_with_use(&g, "bar");
        assert_eq!(pre.successors.len(), 2);
        let exits = dead_end_succs(&g, pre);
        assert_eq!(exits.len(), 1, "expected one exit edge");
        let cont = pre
            .successors
            .iter()
            .copied()
            .find(|s| *s != exits[0])
            .unwrap();
        let cont_block = &g.blocks[cont];
        assert!(
            cont_block
                .statements
                .iter()
                .any(|s| s.defs.iter().any(|d| d.variable == "x")),
            "x def must land on the success continuation"
        );
        assert!(cont_block
            .statements
            .iter()
            .any(|s| s.uses.iter().any(|u| u.variable == "x")));
    }

    #[test]
    fn constant_values_recorded_and_propagated() {
        use strata_core::dataflow::constant_propagation;
        let src = r#"
fn f() -> i64 {
    let x = 5;
    let mut y = x;
    y = 0x10;
    let z = x + 1;
    let n = -3i64;
    x + y + z + n
}
"#;
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("x"), Some(DefValue::Const(ConstValue::Int(5))));
        assert_eq!(def_value("y"), Some(DefValue::Var("x".into())));
        assert!(matches!(def_value("z"), Some(DefValue::Expr(_))));
        assert_eq!(def_value("n"), Some(DefValue::Const(ConstValue::Int(-3))));

        // The tail expression uses x (5), y (overwritten to 0x10=16),
        // z (x + 1 = 6), n (-3).
        let facts = constant_propagation(&g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(16)));
        assert_eq!(by_var.get("n"), Some(&&ConstValue::Int(-3)));
        assert_eq!(by_var.get("z"), Some(&&ConstValue::Int(6)));
    }

    /// `if`/`while` conditions on plain expressions record
    /// [`BranchGuard`]s: the true edge gets the condition, the false
    /// edge its negation. `branch_pruning` then reports edges whose
    /// guard is statically false.
    #[test]
    fn records_branch_guards_and_prunes_dead_edges() {
        use strata_core::dataflow::branch_pruning;

        let src = "fn f() -> i32 {\n\
                   let flag = false;\n\
                   let mut n = 0;\n\
                   if flag { n = 1; }\n\
                   while flag { n = 2; }\n\
                   if n == 0 { n = 3; }\n\
                   n\n\
                   }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);

        // Guards recorded for the `if flag` and `while flag`
        // conditions: `flag` on the true edge, `!flag` on the false
        // edge. `n == 0` guards stay (n is overdefined by the joins).
        let guards: Vec<Expr> = g.branches.iter().map(|b| b.guard.clone()).collect();
        let is_flag = |e: &Expr| matches!(e, Expr::Var(v) if v == "flag");
        let is_not_flag = |e: &Expr| matches!(e, Expr::Unary { op: UnOp::Not, expr } if matches!(**expr, Expr::Var(ref v) if v == "flag"));
        assert!(guards.iter().any(&is_flag));
        assert!(guards.iter().any(&is_not_flag));

        // `flag` is a known `false`: its true-edges are dead while
        // the `!flag` false-edges stay live. `n == 0` stays unknown
        // (n is overdefined across the joins).
        let dead = branch_pruning(&g);
        assert!(!dead.is_empty());
        assert!(dead.iter().all(|d| is_flag(&d.guard)));
    }

    /// `if let` / `while let` conditions carry pattern semantics and
    /// record no guards.
    #[test]
    fn let_conditions_record_no_guards() {
        let src = "fn f(o: Option<i32>) -> i32 {\n\
                   if let Some(x) = o { x } else { 0 }\n\
                   }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        assert!(g.branches.is_empty());
    }

    /// Type-position identifiers (param/`let` ascriptions, item
    /// signatures) count as uses, and `recv.m()`/`Path::m()` calls
    /// record uses for matching well-known trait names.
    #[test]
    fn trait_method_and_type_position_uses() {
        let src = "use std::io::{Read, Write};\n\
                   use std::os::unix::fs::PermissionsExt;\n\
                   fn f(mut b: Vec<u8>, p: std::fs::Permissions) {\n\
                     let _n: usize = b.read_to_end(&mut Vec::new()).unwrap_or(0);\n\
                     let _ = p.mode();\n\
                     let _s: String = String::new();\n\
                   }";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        let uses: Vec<&str> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter().map(|u| u.variable.as_str()))
            .collect();
        // `read_to_end` -> Read; `mode` -> PermissionsExt (and
        // MetadataExt, which also provides `mode` — the documented
        // over-approximation). `String` comes from the `let`
        // ascription.
        assert!(uses.contains(&"Read"), "uses: {uses:?}");
        assert!(uses.contains(&"PermissionsExt"), "uses: {uses:?}");
        assert!(uses.contains(&"String"), "uses: {uses:?}");
    }

    /// An expression-bodied closure whose body is a `match` lowers to
    /// real branches: arm pattern bindings define names used by the
    /// arm values, and nothing leaks to the enclosing function as a
    /// phantom capture use.
    #[test]
    fn closure_expression_body_match_binds_arm_patterns() {
        let src = "enum Fact { CallEdge { caller: String } }\nfn f(facts: Vec<Fact>) -> Vec<String> {\n    facts.into_iter().map(|f| match f {\n        Fact::CallEdge { caller, .. } => caller,\n        _ => panic!(\"expected\"),\n    }).collect()\n}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        let outer = graph_for(&graphs, "f");
        assert!(
            !outer
                .blocks
                .iter()
                .flat_map(|b| &b.statements)
                .flat_map(|s| &s.uses)
                .any(|u| u.variable == "caller"),
            "arm binding leaked as enclosing capture use"
        );
        let closure = graphs
            .iter()
            .find(|g| g.name.starts_with("<closure@"))
            .expect("closure graph");
        assert!(
            closure
                .blocks
                .iter()
                .flat_map(|b| &b.statements)
                .flat_map(|s| &s.defs)
                .any(|d| d.variable == "caller"),
            "arm pattern binding 'caller' has no def"
        );
    }

    /// A macro call in a value-producing leaf position (`matches!` as
    /// a match-arm value feeding `let is_null = match ..`) still binds
    /// the pending result — every arm must define the variable so
    /// must-analyses (available variables, uninitialized uses) see it
    /// on all paths.
    #[test]
    fn macro_value_leaf_binds_pending_result() {
        let src = "fn f(env: &mut BTreeSet<String>, v: &String) -> bool {\n    let is_null = match v {\n        \"a\" => true,\n        \"b\" => env.contains(v),\n        \"c\" => matches!(v, \"c\"),\n        _ => false,\n    };\n    if is_null {\n        return true;\n    }\n    false\n}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // The `if is_null` block (the one using `is_null`) must have a
        // reaching `is_null` def on every predecessor arm: count the
        // blocks that define `is_null` — expect one per match arm.
        let def_blocks: Vec<usize> = g
            .blocks
            .iter()
            .filter(|b| {
                b.statements
                    .iter()
                    .any(|s| s.defs.iter().any(|d| d.variable == "is_null"))
            })
            .map(|b| b.id)
            .collect();
        assert_eq!(def_blocks.len(), 4, "blocks: {def_blocks:?}");
    }

    /// A `let` inside a flattened expression subtree (here a `match`
    /// nested in `Some(..)` inside `return`): pattern bindings are
    /// not uses — only the value's uses and the arm value's uses are
    /// recorded. Flat mode still emits no defs for the inner `let`
    /// (documented approximation).
    #[test]
    fn flattened_let_pattern_bindings_are_not_uses() {
        let src = "enum C { Caret { base: i32, prec: i32 } }\nfn f(part: &str) -> Option<C> {\n    for op in [\">=\", \"^\"] {\n        if let Some(rest) = part.strip_prefix(op) {\n            let rest = rest.trim();\n            return Some(match op {\n                \">=\" => C::Caret { base: 0, prec: 0 },\n                \"^\" => {\n                    let (b, p) = g(rest)?;\n                    C::Caret { base: b, prec: p }\n                }\n                _ => unreachable!(),\n            });\n        }\n    }\n    None\n}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let g = function_graphs(&f).remove(0);
        // `let (b, p)` sits on source row 8 (0-based); the bindings at
        // cols 25/28 must not appear as uses, while the value's
        // `g`/`rest` uses and the arm value's `b`/`p` uses must.
        let uses: Vec<(String, usize, usize)> = g
            .blocks
            .iter()
            .flat_map(|b| &b.statements)
            .flat_map(|s| &s.uses)
            .map(|u| (u.variable.clone(), u.pos.row, u.pos.col))
            .collect();
        assert!(
            !uses.iter().any(|(v, r, _)| v == "b" && *r == 8),
            "pattern binding 'b' recorded as use: {uses:?}"
        );
        assert!(
            !uses.iter().any(|(v, r, _)| v == "p" && *r == 8),
            "pattern binding 'p' recorded as use: {uses:?}"
        );
        assert!(uses.iter().any(|(v, r, _)| v == "b" && *r == 9));
        assert!(uses.iter().any(|(v, r, _)| v == "p" && *r == 9));
        assert!(uses.iter().any(|(v, r, _)| v == "g" && *r == 8));
        assert!(uses.iter().any(|(v, r, _)| v == "rest" && *r == 8));
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let src = "struct S;\nimpl S {\n    fn m(&self, x: i32) -> i32 { x }\n}\nfn f() {}\n";
        let f = RustFile::parse_str(PathBuf::from("t.rs"), src.to_string());
        let graphs = function_graphs(&f);
        assert_eq!(
            graph_for(&graphs, "f").function_id.as_deref(),
            Some("function:t.rs::f")
        );
        assert_eq!(
            graph_for(&graphs, "m").function_id.as_deref(),
            Some("function:t.rs::S::m")
        );
    }
}
