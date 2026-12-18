//! Control-flow graph extraction for C function bodies.
//!
//! Lowers each `function_definition` into a
//! `strata_core::dataflow::FunctionGraph` for data-flow analyses such
//! as reaching definitions and dead-store detection — the C
//! counterpart of `rust::cfg`, `python::cfg`, and `go::cfg`.
//!
//! The builder is shared with the C++ frontend (`cpp::cfg` calls
//! [`build_function_inner`] with C++ name resolution); the C++-only
//! node kinds it additionally lowers — `for_range_loop`,
//! `try_statement`/`catch_clause`, `throw_statement`,
//! `co_return_statement`, `condition_clause` conditions, and
//! `structured_binding_declarator`s — never appear in C inputs.
//!
//! # Supported subset
//!
//! - Declarations: local `declaration`s (one statement per declarator)
//!   — bound names are definitions, initializer expressions and
//!   array bound expressions (VLA bounds) are uses;
//!   function-prototype declarators and `typedef`s bind nothing
//! - Assignments: `=` and op-assign (`+=`, `-=`, ...) via
//!   `assignment_expression`'s `operator` field, `++`/`--` via
//!   `update_expression`; assignments nested inside expressions
//!   (conditions, call arguments, initializers) also bind
//!   definitions
//! - Control flow: `if`/`else if`/`else` (`else_clause`), `for`
//!   (init/condition/update, incl. `for(;;)`), `while`, `do`/`while`,
//!   `switch` with `case_statement`s (fallthrough modeled; `default` is
//!   a `case_statement` without a value), `break`/`continue`,
//!   `return`, `goto`/labels (labeled statements get entry blocks;
//!   forward gotos resolve after the body)
//! - Condition expressions (`if`/`for`/`while`/`do`-`while`) lower
//!   `&&`, `||`, `!`, parentheses, and `?:` into short-circuit
//!   blocks; the same operators in value position (assignment RHS,
//!   initializers, `return`, expression statements, `switch`
//!   discriminant) also split — both outcomes converge on a join so
//!   skipped operands stay unreachable. Top-level comma expressions
//!   in value position emit one statement per operand, preserving
//!   evaluation order; commas and short-circuit operators nested
//!   inside other expressions stay flat
//! - Branch guards: `if`/`while`/`do`-`while` conditions record
//!   [`BranchGuard`]s on every leaf decision edge `gen_cond` emits —
//!   `&&`/`||`/`!`/`?:` operands each guard their own edges (negated
//!   on the falsey edge) — for the `branch-pruning` analysis;
//!   shared with `cpp::cfg`
//! - Preprocessor conditionals inside bodies (`#if`/`#ifdef`/`#else`/
//!   `#elif`) are descended into unconditionally — all branches parse
//! - Function parameters (incl. pointer/array declarators) are
//!   entry-block definitions
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - Nested `function_definition`s (GNU C extension) are separate
//!   scopes: they get their own graph and are skipped inside the
//!   enclosing body
//! - Type expressions (cast types, `sizeof(type)`, declaration
//!   specifiers) are not modeled as uses; `sizeof(expr)` operands are
//! - `&&`/`||`/`!`/`?:` get short-circuit edges in condition position
//!   and at the top level of value positions; nested inside other
//!   expressions they are evaluated straight-line
//! - `switch` case values are evaluated in the head block; statements
//!   before the first `case` run in the head; GNU `case lo ... hi`
//!   ranges are not specially modeled — the `... hi` tail parses as an
//!   `ERROR` node but its identifiers still count as label uses
//! - GNU statement expressions `({ ... })` in value position lower
//!   their inner statements in order, but bindings ignore the
//!   statement expression's block scope (name-only identity)
//! - Array bound expressions (`int a[n]`, multi-dimensional, pointer
//!   to array) count as uses — VLA semantics beyond that are not
//!   modeled; `longjmp`/`setjmp`, `alloca`, and true variable-length
//!   array behavior are not modeled
//! - `goto` kills fallthrough; dead fallthrough lowers into
//!   unreachable orphan blocks (reported by `unreachable-blocks`),
//!   and labels in dead code revive the path only when targeted by
//!   a `goto` (labels inside dead nested blocks may
//!   over-approximate reachability)
//! - Assignments nested inside expressions bind definitions, but
//!   uses/defs within one expression are flattened into a single
//!   statement (no intra-expression ordering) — except top-level
//!   comma operands and short-circuit operands, which emit ordered
//!   statements/blocks
//! - Variable identity is by name only (see `core::dataflow`)

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, BasicBlock, BinOp, BranchGuard, CallRecord,
    ConstValue, DefId, DefValue, Definition, ErrorEdge, Expr, ExprUse, FunctionGraph,
    LoopInduction, LoopRegion, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{declarator_name, function_declarator_for, node_text, CFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const C_CFG_ASSUMPTIONS: &[&str] = &[
    "nested function definitions are separate scopes and are not part of the enclosing function",
    "type expressions are not modeled as uses",
    "&&, ||, !, and ?: get short-circuit edges in condition position and at the top level of value positions (both outcomes converge on a join); nested inside other expressions they are evaluated straight-line",
    "single identifier targets of structured value expressions bind per value leaf — `x = c ? 1 : 2` and `int x = c ? 1 : 2` define `x` in each ternary arm with that arm's DefValue summary (comma right operand, nested ternaries recurse; &&/||/! operands, GNU statement expressions, and non-identifier targets keep a whole-node Top fallback at the join)",
    "top-level comma expressions in value position emit one statement per operand; commas nested inside other expressions are flattened",
    "switch case values are evaluated in the head block; statements before the first case run in the head",
    "goto and plain labels are modeled; dead fallthrough lowers into unreachable orphan blocks reported by `unreachable-blocks`, and labels in dead code revive the path only when goto-targeted",
    "preprocessor conditionals inside bodies are descended into unconditionally",
    "assignments nested inside expressions bind definitions; ordering within one expression is flattened except top-level comma operands and short-circuit operands",
    "GNU statement expressions ({ ... }) in value position lower their inner statements in order; bindings ignore the statement expression's block scope",
    "array bound expressions (incl. VLA bounds) count as uses; variable-length array semantics are not modeled",
    "variable identity is by name only",
];

/// Extract a CFG for every function definition in the file, in source
/// order. The graph `name` is the bare declared name.
pub fn function_graphs(file: &CFile) -> Vec<FunctionGraph> {
    function_graphs_with_variants(file)
        .into_iter()
        .map(|(graph, _)| graph)
        .collect()
}

/// Extract CFGs paired with the [`Variant`] constraints implied by the
/// preprocessor conditionals enclosing each function (see
/// [`super::preproc`]). Functions outside any conditional get the
/// agnostic variant.
pub fn function_graphs_with_variants(file: &CFile) -> Vec<(FunctionGraph, Variant)> {
    graphs_with_variant_fn(file, |node| file.variant_for(&node))
}

/// [`function_graphs_with_variants`] evaluated against compile-command
/// defines (see [`super::preproc::variant_for_source_with_defines`]):
/// `#ifdef`/`defined()` atoms naming a defined macro impose no
/// constraint. `defines` is the macro-name set from
/// `compile_commands::CompileEntry::defined_macros`.
pub fn function_graphs_with_defines(
    file: &CFile,
    defines: &std::collections::BTreeSet<String>,
) -> Vec<(FunctionGraph, Variant)> {
    graphs_with_variant_fn(file, |node| file.variant_for_with_defines(&node, defines))
}

fn graphs_with_variant_fn(
    file: &CFile,
    variant_for: impl Fn(Node) -> Variant,
) -> Vec<(FunctionGraph, Variant)> {
    let mut graphs = Vec::new();
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "function_definition" {
            graphs.push((build_function(&file.source, node), variant_for(node)));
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

fn pos_of(node: &Node) -> SourcePos {
    let p = node.start_position();
    SourcePos {
        row: p.row,
        col: p.column,
    }
}

fn build_function(source: &str, func: Node) -> FunctionGraph {
    let declarator = func.child_by_field_name("declarator");
    let name_node = declarator.and_then(|d| declarator_name(&d));
    let name = name_node
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| "<anonymous>".to_string());
    let mut graph = build_function_inner(
        source,
        func,
        name,
        name_node.and_then(|n| function_declarator_for(&n)),
        true,
        // C has no qualified entity names; the graph label is the
        // bare declared name.
        None,
    );
    // A nameless declarator has no call-graph entity.
    graph.deferred = name_node.is_none();
    graph
}

/// Build a [`FunctionGraph`] for a C++ `lambda_expression`: parameters
/// from the `declarator`'s `parameters` field are entry definitions
/// and the `body` compound statement lowers like a function body.
/// Named `<lambda@LINE:COL>` (1-based, matching the Python/JS
/// convention). Used by `cpp::cfg`'s graph walk and by
/// [`lambda_capture_uses`] for free-variable computation.
pub(crate) fn build_lambda_graph(source: &str, lambda: Node) -> FunctionGraph {
    let p = lambda.start_position();
    let name = format!("<lambda@{}:{}>", p.row + 1, p.column + 1);
    let mut b = CfgBuilder {
        nested_captures: false,
        ..CfgBuilder::new(source)
    };
    let entry = b.new_block();
    b.current = Some(entry);

    if let Some(declarator) = lambda.child_by_field_name("declarator") {
        if let Some(params) = declarator.child_by_field_name("parameters") {
            b.param_defs(params);
        }
    }

    // Init captures (`[z = init]`) bind `z` inside the lambda like a
    // parameter; the init expression evaluates once in the enclosing
    // scope and is recorded there by `lambda_capture_uses`.
    if let Some(captures) = lambda.child_by_field_name("captures") {
        let mut stack = vec![captures];
        while let Some(n) = stack.pop() {
            if n.kind() == "lambda_capture_initializer" {
                if let Some(left) = n.child_by_field_name("left") {
                    let name = node_text(&left, source).to_string();
                    if !name.is_empty() {
                        let def = b.def(&name, pos_of(&left));
                        b.emit(Statement {
                            uses: vec![],
                            defs: vec![def],
                            ..Default::default()
                        });
                    }
                }
                continue;
            }
            let mut c = n.walk();
            for ch in n.named_children(&mut c) {
                stack.push(ch);
            }
        }
    }

    if let Some(body) = lambda.child_by_field_name("body") {
        collect_goto_targets(body, source, &mut b.goto_targets);
        b.gen_seq(body);
    }

    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        deferred: true,
        branches: b.branches,
        error_edges: b.error_edges,
        propagation_exits: b.propagation_exits,
        inductions: b.inductions,
        ..Default::default()
    }
}

/// Variables a C++ lambda reads from the enclosing scope: uses inside
/// its own graph with no reaching definition (parameters and locals
/// are local to the lambda), plus the capture specifier's own reads —
/// `[x]`/`[&y]` capture names and `[z = f()]` initializer expressions
/// evaluate in the enclosing scope. Mirrors
/// [`nested_def_capture_uses`].
fn lambda_capture_uses(lambda: Node, source: &str) -> Vec<VariableUse> {
    let graph = build_lambda_graph(source, lambda);
    let mut seen = HashSet::new();
    let mut out: Vec<VariableUse> = reaching_definitions(&graph)
        .into_iter()
        .filter(|r| r.reaching.is_empty())
        .filter(|r| seen.insert(r.variable.clone()))
        .map(|r| VariableUse {
            variable: r.variable,
            pos: r.use_pos,
        })
        .collect();
    if let Some(captures) = lambda.child_by_field_name("captures") {
        capture_spec_uses(captures, source, &mut out);
    }
    out
}

/// Uses contributed by a `lambda_capture_specifier`: plain capture
/// identifiers are reads of the enclosing scope; an init capture's
/// `right` expression is too, while its `left` name binds inside the
/// lambda (not an enclosing use).
fn capture_spec_uses(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "lambda_capture_initializer" => {
            if let Some(right) = node.child_by_field_name("right") {
                collect_uses(right, source, out);
            }
            return;
        }
        "identifier" => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        capture_spec_uses(child, source, out);
    }
}

/// Shared CFG lowering for one `function_definition`: `name` is the
/// bare declared name and `func_declarator` the name's own
/// `function_declarator` (the parameter-list source), resolved by the
/// caller's frontend helpers. `cpp::cfg` reuses this builder — the
/// C++-only node kinds it additionally handles (`for_range_loop`,
/// `try_statement`/`catch_clause`, `throw_statement`,
/// `co_return_statement`, `condition_clause` conditions, and
/// `structured_binding_declarator`s) never appear in C inputs.
pub(crate) fn build_function_inner(
    source: &str,
    func: Node,
    name: String,
    func_declarator: Option<Node>,
    nested_captures: bool,
    qualifier: Option<String>,
) -> FunctionGraph {
    let mut b = CfgBuilder {
        nested_captures,
        ..CfgBuilder::new(source)
    };
    let entry = b.new_block();
    b.current = Some(entry);

    // Function parameters are entry definitions; type expressions are
    // not modeled as uses. The `parameters` field lives on the inner
    // `function_declarator`, which `function_declarator_for` finds even
    // when pointer/array declarators wrap it (`const char *f(int x)`).
    // Names (with `<paramN>` placeholders for unnamed parameters) are
    // recorded on the graph for interprocedural summaries (2D/D4).
    let mut params = Vec::new();
    if let Some(fd) = func_declarator {
        if let Some(plist) = fd.child_by_field_name("parameters") {
            params = b.param_defs(plist);
        }
    }

    // C++ mem-initializer lists (`: value(v), base(x)`) evaluate
    // before the body; member names are `field_identifier`s (not
    // uses) while argument expressions contribute uses. Inert for C
    // inputs, which never produce `field_initializer_list`.
    let mut fc = func.walk();
    for child in func.named_children(&mut fc) {
        if child.kind() == "field_initializer_list" {
            b.emit_expr_stmt(child);
        }
    }

    if let Some(body) = func.child_by_field_name("body") {
        collect_goto_targets(body, source, &mut b.goto_targets);
        b.gen_seq(body);
    }
    // Resolve forward gotos now that every label is known.
    let pending = std::mem::take(&mut b.pending_gotos);
    for (from, name) in pending {
        if let Some(&t) = b.labels.get(&name) {
            b.edge(from, t);
        }
    }

    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        qualifier,
        branches: b.branches,
        error_edges: b.error_edges,
        propagation_exits: b.propagation_exits,
        inductions: b.inductions,
        ..Default::default()
    }
}

/// Break target for the innermost breakable construct (loop or
/// switch).
struct BreakCtx {
    target: usize,
}

/// Continue target for the innermost loop.
struct LoopCtx {
    continue_target: usize,
}

struct CfgBuilder<'a> {
    source: &'a str,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`break`/`continue`/`goto`).
    current: Option<usize>,
    next_def: usize,
    break_stack: Vec<BreakCtx>,
    loop_stack: Vec<LoopCtx>,
    /// Label name → entry block of the labeled statement.
    labels: HashMap<String, usize>,
    /// `(from_block, label)` gotos whose label was not yet defined.
    pending_gotos: Vec<(usize, String)>,
    /// Labels targeted by some `goto` in the function (pre-scanned so
    /// dead-code labels know whether they revive the path).
    goto_targets: HashSet<String>,
    /// Conditional edges annotated with their guard expressions
    /// (roadmap 2.2 branch guards), consumed by `branch-pruning`.
    branches: Vec<BranchGuard>,
    /// Exception-flow edges (capability X9): try-region → catch-entry
    /// edges recorded by [`Self::gen_try`] (C++ only — C has no
    /// exceptions).
    error_edges: Vec<ErrorEdge>,
    /// Blocks where an uncaught `throw` kills the path (X9
    /// propagation exits; C++ only — C has no `throw`) — see
    /// `docs/decisions/uncaught-propagation-exits.md`.
    propagation_exits: BTreeSet<usize>,
    /// A definition awaiting its value while a structured value
    /// expression lowers (`x = c ? 1 : 2`, `int x = a && b`): each
    /// leaf that produces the value emits `x = <leaf summary>` in its
    /// own block, so ternary arms carry per-arm `DefValue`s instead
    /// of a single `Top` join definition. The counter records how
    /// many definitions were emitted — [`Self::gen_value_result`]
    /// falls back to a whole-node summary at an exit block when a
    /// subtree produced none, and the binding site skips its join
    /// definition once any path emitted. `None` outside value
    /// positions that bind a single identifier.
    pending_result: Option<(Definition, Rc<Cell<u32>>)>,
    /// Whether nested `function_definition`s (GNU C nested functions)
    /// record their free variables as capture uses of the enclosing
    /// function. `true` for C, `false` for C++ (member functions of
    /// local classes cannot capture enclosing locals).
    nested_captures: bool,
    /// Call records gathered while computing a statement's uses,
    /// drained into [`Statement::calls`] by [`Self::emit`].
    pending_calls: Vec<CallRecord>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (capability X10): C-style `for (init; var <cmp> end; step)`
    /// clauses with a single positive step.
    inductions: Vec<LoopInduction>,
}

impl<'a> CfgBuilder<'a> {
    fn new(source: &'a str) -> Self {
        CfgBuilder {
            source,
            blocks: Vec::new(),
            current: None,
            next_def: 0,
            break_stack: Vec::new(),
            loop_stack: Vec::new(),
            labels: HashMap::new(),
            pending_gotos: Vec::new(),
            goto_targets: HashSet::new(),
            branches: Vec::new(),
            error_edges: Vec::new(),
            propagation_exits: BTreeSet::new(),
            pending_result: None,
            nested_captures: false,
            pending_calls: Vec::new(),
            inductions: Vec::new(),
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

    /// Record an edge taken on the exception path (capability X9):
    /// the successor edge plus an [`ErrorEdge`] annotation consumed
    /// by `error-path` analysis.
    fn edge_error(&mut self, from: usize, to: usize) {
        self.edge(from, to);
        self.error_edges.push(ErrorEdge {
            from,
            to,
            panic_calls: None,
        });
    }

    /// If `gen_cond` will lower `node` to a single-block decision
    /// (exactly `edge(c, tt); edge(c, ft)` from the entry block) and
    /// the condition summarizes to an [`Expr`], return that guard —
    /// the true-edge guard; callers negate it for the false edge.
    /// `&&`/`||`/`?:` split into multiple blocks and are rejected, as
    /// are conditions [`rhs_value`] cannot express.
    fn cond_guard(&self, node: Node) -> Option<Expr> {
        if !single_block_cond(node) {
            return None;
        }
        let inner = cond_inner(node)?;
        rhs_value(inner, self.source).map(def_to_expr)
    }

    /// Emit the two edges of a leaf condition decision — `c -> tt`
    /// (operand truthy) and `c -> ft` (operand falsey) — recording
    /// [`BranchGuard`]s when the operand summarizes to an [`Expr`]:
    /// the truthy edge gets the guard, the falsey edge its negation.
    /// `gen_cond` recurses through `&&`/`||`/`!`/`?:`, so each leaf
    /// operand's edges carry that operand's guard — enclosing
    /// operators need no special handling because the polarity is
    /// already encoded in which target each edge points to.
    fn leaf_edges(&mut self, c: usize, node: Node, tt: usize, ft: usize) {
        self.edge(c, tt);
        self.edge(c, ft);
        let Some(g) = self.cond_guard(node) else {
            return;
        };
        self.branches.push(BranchGuard {
            from: c,
            to: tt,
            guard: g.clone(),
        });
        let neg = Expr::Unary {
            op: UnOp::Not,
            expr: Box::new(g),
        };
        self.branches.push(BranchGuard {
            from: c,
            to: ft,
            guard: neg,
        });
    }

    /// Process all named children of a block-like node in order.
    /// Dead fallthrough does not stop the scan: `goto` kills the
    /// path, but a later labeled statement can revive it — and
    /// unlowered dead siblings land in unreachable orphan blocks so
    /// `unreachable-blocks` sees post-terminator dead code.
    fn gen_seq(&mut self, container: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = container.walk();
        for child in container.named_children(&mut cursor) {
            if !is_statement_kind(child.kind()) && child.kind() != "function_definition" {
                continue;
            }
            if self.current.is_none() {
                self.current = Some(self.new_block());
            }
            self.gen_node(child);
        }
    }

    fn gen_node(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "compound_statement" | "declaration_list" => self.gen_seq(node),
            "expression_statement" => {
                let mut cursor = node.walk();
                let expr = node.named_children(&mut cursor).next();
                if let Some(expr) = expr {
                    self.gen_expression(expr);
                }
            }
            "declaration" => self.gen_declaration(node),
            "return_statement" | "co_return_statement" => self.gen_return(node),
            "if_statement" => self.gen_if(node),
            "for_statement" => self.gen_for(node),
            "for_range_loop" => self.gen_for_range(node),
            // C++ `try { ... } catch (...) { ... }`: every block of
            // the try-body region gets an edge to each catch entry
            // (any statement may throw; catch types are unmatched) and
            // normal exits join after the last catch. Catch clauses
            // reached any other way (they cannot appear outside a
            // `try_statement`) lower standalone via `gen_catch`.
            "try_statement" => self.gen_try(node),
            "catch_clause" => self.gen_catch(node),
            // `throw` evaluates its operand then kills the path —
            // inside a `try` body the region edges `gen_try` adds
            // already reach the handlers; outside one the path dies
            // (uncaught propagation to the caller is unmodeled).
            "throw_statement" => {
                if let Some(arg) = first_named_child(node) {
                    self.gen_expression(arg);
                }
                if let Some(b) = self.current {
                    self.propagation_exits.insert(b);
                }
                self.current = None;
            }
            // `co_return` exits the coroutine like `return` (handled
            // by the `return_statement` arm above).
            "while_statement" => self.gen_while(node),
            "do_statement" => self.gen_do_while(node),
            "switch_statement" => self.gen_switch(node),
            "break_statement" | "continue_statement" => self.gen_jump(node),
            "case_statement" => self.gen_case(node),
            "labeled_statement" => self.gen_labeled(node),
            "attributed_statement" => self.gen_seq(node),
            "else_clause" => self.gen_seq(node),
            "goto_statement" => self.gen_goto(node),
            // Nested `function_definition`s (GNU C extension) get
            // their own graphs; their free variables are capture uses
            // of the enclosing function (nested functions can read
            // enclosing locals). `goto_statement` labels, empty `;`,
            // local `typedef`s, preprocessor directives/defs, and
            // attribute specifiers have no data-flow effect here.
            "function_definition" if self.nested_captures => {
                let uses = nested_def_capture_uses(node, self.source);
                if !uses.is_empty() {
                    self.emit(Statement {
                        uses,
                        defs: vec![],

                        expr_uses: Vec::new(),

                        ..Default::default()
                    });
                }
            }
            // C++ (and C input without the flag): nested definitions
            // stay unanalyzed.
            "function_definition" => {}
            "type_definition"
            | "preproc_call"
            | "preproc_def"
            | "preproc_function_def"
            | "preproc_include"
            | "preproc_directive"
            | "attribute_declaration"
            | "attribute_specifier"
            | "comment" => {}
            // Preprocessor conditionals: descend into every branch's
            // statements unconditionally (all branches parse). The
            // `#if`/`#elif` condition expressions are not statement
            // kinds, so `gen_seq` skips them.
            "preproc_if" | "preproc_ifdef" | "preproc_elif" | "preproc_elifdef"
            | "preproc_else" => self.gen_seq(node),
            _ => self.gen_expression(node),
        }
    }

    /// Generate an expression position: assignments and updates bind
    /// definitions; `comma_expression` recurses so `a = 1, b++` binds
    /// both; everything else goes through `gen_value` (short-circuit
    /// operators get real control flow, the rest contribute uses).
    fn gen_expression(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "assignment_expression" => self.gen_assignment(node),
            "update_expression" => self.gen_update(node),
            "comma_expression" => {
                if let Some(left) = node.child_by_field_name("left") {
                    self.gen_expression(left);
                }
                if let Some(right) = node.child_by_field_name("right") {
                    self.gen_expression(right);
                }
            }
            _ => self.gen_value(node),
        }
    }

    /// Value-position expression: top-level comma operands emit one
    /// statement each (evaluation order preserved) and short-circuit
    /// operators (`&&`/`||`/`?:`, `!` over them) split into blocks
    /// whose outcomes converge on a join — skipped operands stay
    /// unreachable. Everything else is a flat uses/definitions
    /// statement.
    fn gen_value(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let n = unparen(node);
        match n.kind() {
            "comma_expression" => {
                // Only the right operand yields the value; the left
                // is evaluated for effect and must not bind.
                if let Some(left) = n.child_by_field_name("left") {
                    let saved = self.pending_result.take();
                    self.gen_value(left);
                    self.pending_result = saved;
                }
                if let Some(right) = n.child_by_field_name("right") {
                    self.gen_value_result(right);
                }
            }
            "compound_statement" => {
                // GNU statement expression `({ ... })`: the inner
                // statements lower in order. Bindings ignore the
                // statement expression's block scope (name-only
                // identity — the same approximation as Rust `block`
                // expressions in value position). The tail-value
                // discipline is not applied inside: a pending result
                // binding is parked for the whole construct and the
                // join fallback summarizes it (`Top`).
                let saved = self.pending_result.take();
                self.gen_seq(n);
                self.pending_result = saved;
            }
            // C++ `condition_clause` in value position (`switch`
            // discriminant): lower any init statement first, then
            // unwrap to the condition expression. A condition
            // declaration binds its names; the declared variable's
            // value is the discriminant — unmodeled, so nothing more
            // is emitted.
            "condition_clause" => {
                if let Some(init) = n.child_by_field_name("initializer") {
                    self.gen_init_statement(init);
                }
                match n.child_by_field_name("value") {
                    Some(inner) if inner.kind() == "declaration" => {
                        self.gen_condition_declaration(inner);
                    }
                    Some(inner) => self.gen_value_result(inner),
                    None => self.emit_expr_stmt(n),
                }
            }
            "conditional_expression" if self.current.is_some() => {
                // `cond ? cons : alt` in value position: the condition
                // picks which arm's value the expression yields. Each
                // arm lowers as a value into blocks whose exits edge
                // to a join, so a pending result binding distributes
                // to the arms' leaves (and each arm gets a fallback
                // definition when it emits none).
                let join = self.new_block();
                let cons_b = self.new_block();
                let alt_b = self.new_block();
                let c = self.current.expect("gen_value requires a live path");
                // The condition is not a value: park the binding
                // while it lowers (its operand leaves must not bind).
                let saved = self.pending_result.take();
                match n.child_by_field_name("condition") {
                    Some(cond) => self.gen_cond(cond, cons_b, alt_b),
                    None => {
                        self.edge(c, cons_b);
                        self.edge(c, alt_b);
                    }
                }
                self.pending_result = saved;
                self.current = Some(cons_b);
                match n.child_by_field_name("consequence") {
                    Some(cons) => self.gen_value_result(cons),
                    None => {
                        self.edge(cons_b, join);
                        self.edge(cons_b, join);
                    }
                }
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
                self.current = Some(alt_b);
                match n.child_by_field_name("alternative") {
                    Some(alt) => self.gen_value_result(alt),
                    None => {
                        self.edge(alt_b, join);
                        self.edge(alt_b, join);
                    }
                }
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
                self.current = Some(join);
            }
            _ if short_circuit_value(n) && self.current.is_some() => {
                // `&&`/`||`/`!` operands do not yield the value (the
                // expression's truth value does): park the binding
                // while the condition-style lowering runs; the
                // [`Self::gen_value_result`] fallback summarizes the
                // whole node at the join.
                let join = self.new_block();
                let saved = self.pending_result.take();
                self.gen_cond(n, join, join);
                self.pending_result = saved;
                self.current = Some(join);
            }
            _ => self.emit_expr_stmt(n),
        }
    }

    /// `lhs = rhs` / `lhs op= rhs`: RHS uses, then the target — an
    /// identifier is a definition (also a use for op-assign); other
    /// target shapes (`*p`, `s.f`, `a[i]`) evaluate as uses.
    fn gen_assignment(&mut self, node: Node) {
        let reads_target = node
            .child_by_field_name("operator")
            .is_some_and(|op| node_text(&op, self.source) != "=");

        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();
        if let Some(right) = node.child_by_field_name("right") {
            if structured_value(right) {
                // Structured RHS (`x = a && b`, `x = c ? p : q`,
                // `x = (p, q)`): real control flow / ordered comma
                // statements. Non-identifier targets contribute
                // place uses evaluated before the RHS; identifier
                // targets (compound reads included) bind after it.
                let ident_target = node
                    .child_by_field_name("left")
                    .is_some_and(|l| l.kind() == "identifier");
                let left_place_exprs = if ident_target {
                    Vec::new()
                } else {
                    node.child_by_field_name("left")
                        .map(|l| self.expr_uses_of(l))
                        .unwrap_or_default()
                };
                let (t_uses, t_defs) = node
                    .child_by_field_name("left")
                    .map(|l| self.assign_target_parts(l, reads_target))
                    .unwrap_or_default();
                let (pre, post) = if ident_target {
                    (Vec::new(), t_uses)
                } else {
                    (t_uses, Vec::new())
                };
                if !pre.is_empty() || !left_place_exprs.is_empty() || !self.pending_calls.is_empty()
                {
                    self.emit(Statement {
                        uses: pre,
                        defs: Vec::new(),
                        expr_uses: left_place_exprs,

                        ..Default::default()
                    });
                }
                // A plain `x = <structured>` binds `x` per value leaf
                // (e.g. `x = c ? 1 : 2` defines `x` in each arm);
                // compound targets (`x += ..`) and non-identifier
                // targets keep the post-value join definition.
                let result = (!reads_target && t_defs.len() == 1)
                    .then(|| (t_defs[0].clone(), Rc::new(Cell::new(0u32))));
                if result.is_some() {
                    self.pending_result = result.clone();
                }
                self.gen_value_result(right);
                self.pending_result = None;
                let t_defs = if result.is_some_and(|(_, emitted)| emitted.get() > 0) {
                    Vec::new()
                } else {
                    t_defs
                };
                if !post.is_empty() || !t_defs.is_empty() || !self.pending_calls.is_empty() {
                    self.emit(Statement {
                        uses: post,
                        defs: t_defs,

                        expr_uses: Vec::new(),

                        ..Default::default()
                    });
                }
                return;
            }
            let (u, d) = self.expr_parts(right);
            uses.extend(u);
            defs.extend(d);
            expr_uses.extend(self.expr_uses_of(right));
        }
        if let Some(left) = node.child_by_field_name("left") {
            let (u, d) = self.assign_target_parts(left, reads_target);
            uses.extend(u);
            defs.extend(d);
            expr_uses.extend(self.expr_uses_of(left));
        }
        // `x = <literal|ident>`: record the summarized RHS for
        // constant propagation (plain identifier targets only).
        // Compound assigns (`x += e`) record the spelled-out
        // `x <op> e` value for arithmetic ops so they feed constant
        // propagation and satisfy induction update shapes.
        if defs.len() == 1 {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                if l.kind() == "identifier" {
                    if reads_target {
                        defs[0].value = node
                            .child_by_field_name("operator")
                            .and_then(|op| compound_assign_op(node_text(&op, self.source)))
                            .and_then(|bop| {
                                expr_summary(r, self.source).map(|re| {
                                    DefValue::Expr(Expr::Binary {
                                        op: bop,
                                        lhs: Box::new(Expr::Var(
                                            node_text(&l, self.source).to_string(),
                                        )),
                                        rhs: Box::new(re),
                                    })
                                })
                            });
                    } else {
                        defs[0].value = rhs_value(r, self.source);
                        defs[0].rhs_is_call = is_bare_call(r);
                    }
                }
            }
        }
        self.emit(Statement {
            uses,
            defs,
            expr_uses,

            ..Default::default()
        });
    }

    /// `++x` / `x--`: the argument is read and written when it is a
    /// plain identifier; other operand shapes contribute uses only.
    /// Identifier targets record the spelled-out `x + 1`/`x - 1`
    /// value so updates feed constant propagation and induction
    /// update shapes.
    fn gen_update(&mut self, node: Node) {
        let Some(arg) = node.child_by_field_name("argument") else {
            return;
        };
        let (uses, mut defs) = self.assign_target_parts(arg, true);
        if defs.len() == 1 && arg.kind() == "identifier" {
            let bop = node.child_by_field_name("operator").and_then(|op| {
                match node_text(&op, self.source) {
                    "++" => Some(BinOp::Add),
                    "--" => Some(BinOp::Sub),
                    _ => None,
                }
            });
            if let Some(bop) = bop {
                defs[0].value = Some(DefValue::Expr(Expr::Binary {
                    op: bop,
                    lhs: Box::new(Expr::Var(node_text(&arg, self.source).to_string())),
                    rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                }));
            }
        }
        let expr_uses = self.expr_uses_of(arg);
        if !uses.is_empty()
            || !defs.is_empty()
            || !expr_uses.is_empty()
            || !self.pending_calls.is_empty()
        {
            self.emit(Statement {
                uses,
                defs,
                expr_uses,

                ..Default::default()
            });
        }
    }

    /// Uses and definitions for one assignment/update target.
    /// Identifiers are definitions (also a use when the target is
    /// read first); other shapes evaluate as uses.
    fn assign_target_parts(
        &mut self,
        node: Node,
        reads_target: bool,
    ) -> (Vec<VariableUse>, Vec<Definition>) {
        if node.kind() == "identifier" {
            let name = node_text(&node, self.source).to_string();
            let pos = pos_of(&node);
            let uses = if reads_target {
                vec![VariableUse {
                    variable: name.clone(),
                    pos,
                }]
            } else {
                Vec::new()
            };
            (uses, vec![self.def(&name, pos)])
        } else {
            (self.node_uses(node), Vec::new())
        }
    }

    /// Uses and definitions contributed by an expression subtree.
    /// Nested `assignment_expression`/`update_expression`/
    /// `comma_expression` descendants bind their identifier targets
    /// as definitions (e.g. `while ((c = getc()) != EOF)`), so
    /// conditions, case values, call arguments, and initializer
    /// expressions all route through this.
    fn expr_parts(&mut self, node: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let mut uses = Vec::new();
        let mut bindings = Vec::new();
        collect_expr_parts(node, self.source, &mut uses, &mut bindings);
        collect_calls(node, self.source, &mut self.pending_calls);
        let defs = bindings
            .into_iter()
            .map(|(name, pos)| self.def(&name, pos))
            .collect();
        (uses, defs)
    }

    /// Compound expressions read inside an expression subtree — the
    /// [`ExprUse`] counterpart of [`Self::expr_parts`].
    fn expr_uses_of(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        collect_expr_uses(node, self.source, &mut out);
        out
    }

    /// Definitions a value-position leaf expression contributes to a
    /// pending result binding (`x = c ? <leaf> : ..`): the leaf's
    /// summarized RHS becomes `x`'s definition in this block.
    fn result_defs(&mut self, node: Node) -> Vec<Definition> {
        let Some((def, emitted)) = self.pending_result.clone() else {
            return Vec::new();
        };
        let mut d = def;
        d.value = rhs_value(node, self.source);
        d.rhs_is_call = is_bare_call(node);
        emitted.set(emitted.get() + 1);
        vec![d]
    }

    /// Lower `node` as a value that may bind a pending result: after
    /// `gen_value`, any live exit block that saw no leaf emission
    /// gets a fallback definition summarizing the whole node (often
    /// `Top` — e.g. `&&`/`||` operands never reach leaf position).
    fn gen_value_result(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some((def, emitted)) = self.pending_result.clone() else {
            self.gen_value(node);
            return;
        };
        let before = emitted.get();
        self.gen_value(node);
        if emitted.get() == before && self.current.is_some() {
            let mut d = def;
            d.value = rhs_value(node, self.source);
            d.rhs_is_call = is_bare_call(node);
            emitted.set(emitted.get() + 1);
            self.emit(Statement {
                uses: vec![],
                defs: vec![d],

                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
    }

    /// Emit uses and definitions of an expression-ish node into the
    /// current block.
    fn emit_expr_stmt(&mut self, node: Node) {
        let (uses, mut defs) = self.expr_parts(node);
        let expr_uses = self.expr_uses_of(node);
        defs.extend(self.result_defs(node));
        if uses.is_empty()
            && expr_uses.is_empty()
            && defs.is_empty()
            && self.pending_calls.is_empty()
        {
            return;
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// `return [expr]` / `co_return [expr]`: a structured operand
    /// (`return a && b;`, `return c ? x : y;`, `return (p, q);`)
    /// lowers to real control flow / ordered statements; every form
    /// also records a [`ReturnValue`] marker for interprocedural
    /// summaries — no operand is a unit exit, a single operand
    /// summarizes, anything else stays an unsummarized value exit.
    /// The path dies after.
    fn gen_return(&mut self, node: Node) {
        let operand = first_named_child(node).filter(|n| n.kind() != "comment");
        let structured = operand.is_some_and(|e| structured_value(e));
        if structured {
            self.gen_value(operand.expect("structured operand"));
        } else {
            self.emit_expr_stmt(node);
        }
        let rv = ReturnValue {
            expr: operand
                .filter(|_| !structured)
                .and_then(|e| expr_summary(e, self.source)),
            unit: operand.is_none(),
            pos: pos_of(&node),
        };
        self.emit(Statement {
            returns: vec![rv],
            ..Default::default()
        });
        self.current = None;
    }

    /// Generate a condition expression as real control flow: `&&`,
    /// `||`, `!`, parentheses, and `?:` split evaluation into blocks
    /// with short-circuit edges to `tt` (truthy) / `ft` (falsy).
    /// Every other expression emits flat uses/defs into the current
    /// block and branches on its truthiness — the same approximation
    /// as before for non-logical operators.
    ///
    /// `self.current` must be live on entry; it is left pointing at
    /// the last-evaluated block (callers always overwrite it).
    fn gen_cond(&mut self, node: Node, tt: usize, ft: usize) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };
        match node.kind() {
            "parenthesized_expression" => {
                let mut cursor = node.walk();
                let inner = node.named_children(&mut cursor).next();
                match inner {
                    Some(inner) => self.gen_cond(inner, tt, ft),
                    None => {
                        self.edge(c, tt);
                        self.edge(c, ft);
                    }
                }
            }
            "binary_expression" => match logical_operator(node) {
                Some("&&") => {
                    // Left false skips the right operand entirely.
                    let mid = self.new_block();
                    match node.child_by_field_name("left") {
                        Some(left) => self.gen_cond(left, mid, ft),
                        None => {
                            self.edge(c, tt);
                            self.edge(c, ft);
                        }
                    }
                    self.current = Some(mid);
                    match node.child_by_field_name("right") {
                        Some(right) => self.gen_cond(right, tt, ft),
                        None => {
                            self.edge(mid, tt);
                            self.edge(mid, ft);
                        }
                    }
                }
                Some("||") => {
                    // Left true skips the right operand entirely.
                    let mid = self.new_block();
                    match node.child_by_field_name("left") {
                        Some(left) => self.gen_cond(left, tt, mid),
                        None => {
                            self.edge(c, tt);
                            self.edge(c, ft);
                        }
                    }
                    self.current = Some(mid);
                    match node.child_by_field_name("right") {
                        Some(right) => self.gen_cond(right, tt, ft),
                        None => {
                            self.edge(mid, tt);
                            self.edge(mid, ft);
                        }
                    }
                }
                _ => {
                    self.emit_expr_stmt(node);
                    self.leaf_edges(c, node, tt, ft);
                }
            },
            "unary_expression" if is_logical_not(node) => {
                // `!expr` swaps the truthy/falsy targets.
                match node.child_by_field_name("argument") {
                    Some(arg) => self.gen_cond(arg, ft, tt),
                    None => {
                        self.edge(c, tt);
                        self.edge(c, ft);
                    }
                }
            }
            "conditional_expression" => {
                // `cond ? cons : alt` in condition position: the
                // condition picks which operand is evaluated, and the
                // chosen operand's truthiness decides the branch.
                let cons_b = self.new_block();
                let alt_b = self.new_block();
                match node.child_by_field_name("condition") {
                    Some(cond) => self.gen_cond(cond, cons_b, alt_b),
                    None => {
                        self.edge(c, cons_b);
                        self.edge(c, alt_b);
                    }
                }
                self.current = Some(cons_b);
                match node.child_by_field_name("consequence") {
                    Some(cons) => self.gen_cond(cons, tt, ft),
                    None => {
                        self.edge(cons_b, tt);
                        self.edge(cons_b, ft);
                    }
                }
                self.current = Some(alt_b);
                match node.child_by_field_name("alternative") {
                    Some(alt) => self.gen_cond(alt, tt, ft),
                    None => {
                        self.edge(alt_b, tt);
                        self.edge(alt_b, ft);
                    }
                }
            }
            // C++ `if (init; cond)`/`while`/`for`/`switch` conditions
            // wrap the pieces in a `condition_clause`: the init
            // statement lowers first on the current path, then the
            // condition. A condition *declaration* (`if (T x = e)`)
            // binds the declared names; its contextual-bool test is
            // unmodeled so both edges are taken.
            "condition_clause" => {
                if let Some(init) = node.child_by_field_name("initializer") {
                    self.gen_init_statement(init);
                }
                if self.current.is_none() {
                    return;
                }
                match node.child_by_field_name("value") {
                    Some(inner) if inner.kind() == "declaration" => {
                        self.gen_condition_declaration(inner);
                        if let Some(c2) = self.current {
                            self.edge(c2, tt);
                            self.edge(c2, ft);
                        }
                    }
                    Some(inner) => self.gen_cond(inner, tt, ft),
                    None => {
                        if let Some(c2) = self.current {
                            self.edge(c2, tt);
                            self.edge(c2, ft);
                        }
                    }
                }
            }
            _ => {
                self.emit_expr_stmt(node);
                self.leaf_edges(c, node, tt, ft);
            }
        }
    }

    /// `if (cond) stmt [else stmt]` — `gen_cond` lowers the condition
    /// (including `&&`/`||`/`!`/`?:` short-circuit) into edges to the
    /// then/else blocks; `else if` nests as an `if_statement` inside
    /// `else_clause`.
    fn gen_if(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if self.current.is_none() {
            return;
        }

        let join = self.new_block();
        let then_b = self.new_block();
        let alternative = node.child_by_field_name("alternative");
        let else_b = alternative.map(|_| self.new_block());
        let false_target = else_b.unwrap_or(join);

        if let Some(cond) = node.child_by_field_name("condition") {
            self.gen_cond(cond, then_b, false_target);
        }
        self.current = Some(then_b);
        if let Some(cons) = node.child_by_field_name("consequence") {
            self.gen_node(cons);
        }
        if let Some(t) = self.current.take() {
            self.edge(t, join);
        }

        if let (Some(eb), Some(alt)) = (else_b, alternative) {
            self.current = Some(eb);
            // `else_clause` wraps the alternative statement; descend.
            self.gen_node(alt);
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
    }

    /// `for (init; cond; update) stmt` in all its forms, including
    /// `for(;;)` and declaration initializers.
    fn gen_for(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        if let Some(init) = node.child_by_field_name("initializer") {
            if init.kind() == "declaration" {
                self.gen_node(init);
            } else {
                self.gen_expression(init);
            }
            if self.current.is_none() {
                return;
            }
        }
        let c = self.current.unwrap_or(c);

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();
        let update_b = node.child_by_field_name("update").map(|_| self.new_block());
        let continue_target = update_b.unwrap_or(cond_b);

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        match node.child_by_field_name("condition") {
            Some(cond) => self.gen_cond(cond, body_b, done),
            // Infinite loop: only `break` reaches `done`.
            None => self.edge(cond_b, body_b),
        }

        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx { continue_target });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, continue_target);
        }

        if let (Some(ub), Some(update)) = (update_b, node.child_by_field_name("update")) {
            self.current = Some(ub);
            self.gen_expression(update);
            // The update always runs at the end of an iteration that
            // reaches it; simple statements cannot kill the path.
            self.edge(ub, cond_b);
        }
        self.current = Some(done);
        if let Some(ind) = self.for_induction(node, cond_b, body_b, update_b, done) {
            self.inductions.push(ind);
        }
    }

    /// Recognize `for (init; var <cmp> end; step)` induction — the
    /// C-style clause shape (`for (i = 0; i < n; i++)`,
    /// `for (int i = 0; i <= n; i += k)`, and the descending
    /// `for (i = n; i > 0; i--)`). Only `<`/`<=`/`>`/`>=` conditions
    /// with the variable on either side and a single constant step
    /// toward `end` record; every other shape stays unmodeled.
    fn for_induction(
        &self,
        node: Node,
        cond_b: usize,
        body_b: usize,
        update_b: Option<usize>,
        done: usize,
    ) -> Option<LoopInduction> {
        // Condition: `var <cmp> end`, variable on either side —
        // `end > var` flips the comparison. When both sides are
        // identifiers, try the left binding first, then the right
        // (`n > i` updates `i`, not `n`).
        let cond = node.child_by_field_name("condition")?;
        if cond.kind() != "binary_expression" {
            return None;
        }
        let op = cond.child_by_field_name("operator")?;
        let op_text = node_text(&op, self.source);
        let lhs = cond.child_by_field_name("left")?;
        let rhs = cond.child_by_field_name("right")?;
        let pos = pos_of(&cond);
        for (var_side, end_side, op_text) in
            [(lhs, rhs, op_text), (rhs, lhs, flip_cmp_text(op_text))]
        {
            if var_side.kind() != "identifier" {
                continue;
            }
            let (inclusive, descending) = match op_text {
                "<" => (false, false),
                "<=" => (true, false),
                ">" => (false, true),
                ">=" => (true, true),
                _ => continue,
            };
            let var = node_text(&var_side, self.source).to_string();
            let Some(end) = expr_summary(end_side, self.source) else {
                continue;
            };
            if let Some(ind) = self.for_induction_for(
                node, cond_b, body_b, update_b, done, var, end, inclusive, descending, pos,
            ) {
                return Some(ind);
            }
        }
        None
    }

    /// The update/init checks shared by every `for`-clause induction
    /// candidate: a single constant step on `var` toward `end` and a
    /// best-effort summarized start.
    #[allow(clippy::too_many_arguments)]
    fn for_induction_for(
        &self,
        node: Node,
        cond_b: usize,
        body_b: usize,
        update_b: Option<usize>,
        done: usize,
        var: String,
        end: Expr,
        inclusive: bool,
        descending: bool,
        pos: SourcePos,
    ) -> Option<LoopInduction> {
        // The update must be a single constant step on `var`,
        // directed toward `end` (`++`/`+= k` ascending, `--`/`-= k`
        // descending).
        let update = node.child_by_field_name("update")?;
        if !self.is_step(update, &var, descending) {
            return None;
        }

        // `start` is best-effort: the initializer's summary when it
        // binds `var` to a summable expression (`i = 0`,
        // `int i = 0`); `None` leaves the lower bound open (e.g.
        // `for (; i < n; i++)` or a call initializer).
        let start = self.for_init_start(node, &var);

        Some(LoopInduction {
            var,
            start,
            end: Some(end),
            inclusive,
            descending,
            step: None,
            pos,
            region: Some(LoopRegion {
                header: cond_b,
                body: body_b,
                latch: update_b.unwrap_or(cond_b),
                exit: done,
            }),
        })
    }

    /// Summary of the `for` initializer's bound for `var`, when the
    /// initializer binds it (`i = e` or a lone `T i = e`
    /// declaration). Anything else — no initializer, a different
    /// target, multiple declarators — yields `None`.
    fn for_init_start(&self, node: Node, var: &str) -> Option<Expr> {
        let init = node.child_by_field_name("initializer")?;
        let (target, value) = match init.kind() {
            "declaration" => {
                let mut cursor = init.walk();
                let mut declarators = init
                    .children(&mut cursor)
                    .filter(|c| c.kind() == "init_declarator");
                let d = declarators.next()?;
                if declarators.next().is_some() {
                    return None;
                }
                (
                    d.child_by_field_name("declarator")?,
                    d.child_by_field_name("value"),
                )
            }
            "assignment_expression" => {
                let op = init.child_by_field_name("operator")?;
                if node_text(&op, self.source) != "=" {
                    return None;
                }
                (
                    init.child_by_field_name("left")?,
                    init.child_by_field_name("right"),
                )
            }
            _ => return None,
        };
        if target.kind() != "identifier" || node_text(&target, self.source) != var {
            return None;
        }
        value.and_then(|v| expr_summary(v, self.source))
    }

    /// Whether `update` is a single positive step on `var`:
    /// `var++`/`++var`, `var += k`, or `var = var + k` /
    /// `var = k + var` with `k` a positive integer constant.
    /// Whether `update` is a single constant step on `var` directed
    /// toward the loop bound: `i++`/`i += k`/`i = i + k` ascending,
    /// `i--`/`i -= k`/`i = i - k` descending (`i = k - i` is not
    /// monotone and never matches).
    fn is_step(&self, update: Node, var: &str, descending: bool) -> bool {
        let is_var = |n: Node| n.kind() == "identifier" && node_text(&n, self.source) == var;
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        match update.kind() {
            "update_expression" => {
                let want = if descending { "--" } else { "++" };
                update
                    .child_by_field_name("operator")
                    .is_some_and(|op| node_text(&op, self.source) == want)
                    && update.child_by_field_name("argument").is_some_and(is_var)
            }
            "assignment_expression" => {
                let Some(op) = update.child_by_field_name("operator") else {
                    return false;
                };
                let Some(left) = update.child_by_field_name("left") else {
                    return false;
                };
                if !is_var(left) {
                    return false;
                }
                let Some(right) = update.child_by_field_name("right") else {
                    return false;
                };
                let compound = if descending { "-=" } else { "+=" };
                let step_op = if descending { BinOp::Sub } else { BinOp::Add };
                match node_text(&op, self.source) {
                    op_text if op_text == compound => {
                        expr_summary(right, self.source).is_some_and(|e| pos_const(&e))
                    }
                    "=" => match (right.kind(), expr_summary(right, self.source)) {
                        ("binary_expression", Some(Expr::Binary { op, lhs, rhs }))
                            if op == step_op =>
                        {
                            if descending {
                                // `i = i - k` only — `i = k - i`
                                // is not a monotone step.
                                matches!(&*lhs, Expr::Var(v) if *v == var) && pos_const(&rhs)
                            } else {
                                let var_side = |e: &Expr| matches!(e, Expr::Var(v) if *v == var);
                                var_side(&lhs) && pos_const(&rhs)
                                    || var_side(&rhs) && pos_const(&lhs)
                            }
                        }
                        _ => false,
                    },
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `for (type declarator : iterable) stmt` (C++ range-for). The
    /// iterable is evaluated once before the loop; the loop variable
    /// binds at the top of each iteration; the has-next condition is
    /// unknown, so the loop head branches to the body and the exit
    /// unconditionally. `continue` re-enters the body block, so the
    /// binding is re-emitted per iteration.
    fn gen_for_range(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        if let Some(right) = node.child_by_field_name("right") {
            self.gen_expression(right);
            if self.current.is_none() {
                return;
            }
        }
        let c = self.current.unwrap_or(c);

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();

        self.edge(c, cond_b);
        self.edge(cond_b, body_b);
        self.edge(cond_b, done);

        self.current = Some(body_b);
        if let Some(declarator) = node.child_by_field_name("declarator") {
            let mut names = Vec::new();
            binding_names(declarator, self.source, &mut names);
            if !names.is_empty() {
                let defs = names
                    .into_iter()
                    .map(|(name, pos)| self.def(&name, pos))
                    .collect();
                self.emit(Statement {
                    uses: Vec::new(),
                    defs,
                    expr_uses: Vec::new(),

                    ..Default::default()
                });
            }
        }
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: cond_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b);
        }
        self.current = Some(done);
    }

    /// `while (cond) stmt`: condition block branches to body or exit;
    /// body end loops back to the condition.
    fn gen_while(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        match node.child_by_field_name("condition") {
            Some(cond) => self.gen_cond(cond, body_b, done),
            None => {
                self.edge(cond_b, body_b);
                self.edge(cond_b, done);
            }
        }

        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: cond_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b);
        }

        // X10 while-style slice: `while var <cmp> end { ...;
        // var++ / var += k / var = var + k }` records induction
        // bounds when the update is the region's single definition
        // positioned so no use can observe the post-update value.
        if let Some(cond) = node.child_by_field_name("condition") {
            if let Some(ind) = self.while_induction(cond, c, cond_b, body_b, done) {
                self.inductions.push(ind);
            }
        }
        self.current = Some(done);
    }

    /// X10 while-style slice: recognize `while var <cmp> end` with a
    /// single constant-step update of `var` inside the body and
    /// record the induction bounds. Mirrors the Rust `while`
    /// producer — `<`/`<=`/`>`/`>=` conditions with the variable on
    /// the left; the step must be `var++`/`var--`, `var += k`/
    /// `var -= k`, or `var = var + k`/`var = var - k` with `k` a
    /// positive integer constant, direction-matched to the
    /// comparison. The update must be the region's *single*
    /// definition of `var`, live in a block whose only successor is
    /// the condition header, with no later use of `var` in that
    /// block. `start` is the last pre-header `var` definition when
    /// its value summarizes to an expression.
    fn while_induction(
        &self,
        cond: Node,
        pre: usize,
        header: usize,
        body: usize,
        exit: usize,
    ) -> Option<LoopInduction> {
        // Condition: `var <cmp> end`, variable on either side — `end
        // > var` flips the comparison. `while` conditions arrive
        // wrapped in `parenthesized_expression`.
        let cond = unparen(cond);
        if cond.kind() != "binary_expression" {
            return None;
        }
        let op = cond.child_by_field_name("operator")?;
        let op_text = node_text(&op, self.source);
        let lhs = cond.child_by_field_name("left")?;
        let rhs = cond.child_by_field_name("right")?;
        // `var <cmp> end` with the variable on either side — `end >
        // var` flips the comparison. When both sides are identifiers,
        // try the left binding first, then the right (`n > i`
        // updates `i`, not `n`).
        let pos = pos_of(&cond);
        for (var_side, end_side, op_text) in
            [(lhs, rhs, op_text), (rhs, lhs, flip_cmp_text(op_text))]
        {
            if var_side.kind() != "identifier" {
                continue;
            }
            let (inclusive, descending) = match op_text {
                "<" => (false, false),
                "<=" => (true, false),
                ">" => (false, true),
                ">=" => (true, true),
                _ => continue,
            };
            let var = node_text(&var_side, self.source).to_string();
            let Some(end) = expr_summary(end_side, self.source) else {
                continue;
            };
            if let Some(ind) = self.while_induction_for(
                var, end, inclusive, descending, pre, header, body, exit, pos,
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
        // integer constant — the def's spelled-out `x <op> e` value
        // (`i++` → `i + 1`, `i += k` → `i + k`, `i = i + k` →
        // `i + k` ascending; `i--`/`i -= k`/`i = i - k` descending).
        // `i = k - i` is not monotone and never matches.
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        match &def.value {
            Some(DefValue::Expr(Expr::Binary { op, lhs, rhs })) => {
                let var_side = |e: &Expr| matches!(e, Expr::Var(v) if *v == var);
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
        // block, when its value summarizes to an expression.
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

    /// `do stmt while (cond)`: body runs first, then the condition
    /// decides between looping back and exiting.
    fn gen_do_while(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let body_b = self.new_block();
        let cond_b = self.new_block();

        self.edge(c, body_b);
        self.current = Some(body_b);
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: cond_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b);
        }

        self.current = Some(cond_b);
        match node.child_by_field_name("condition") {
            Some(cond) => self.gen_cond(cond, body_b, done),
            None => {
                self.edge(cond_b, body_b);
                self.edge(cond_b, done);
            }
        }
        self.current = Some(done);
    }

    /// `switch (cond) { case v: ... default: ... }`.
    ///
    /// Approximation: the head block holds the condition uses; every
    /// `case_statement` gets a block reachable from the head; a case
    /// body that falls through edges into the next case block (C
    /// fallthrough), while `break`/`return` kill the path naturally.
    /// `default` is a `case_statement` without a `value` field.
    fn gen_switch(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let head = self.new_block();
        self.edge(c, head);
        self.current = Some(head);

        if let Some(cond) = node.child_by_field_name("condition") {
            self.gen_value(cond);
        }

        // Case value expressions are evaluated in the head block — an
        // approximation of C's sequential matching. GNU `case lo ...
        // hi` ranges parse the `... hi` tail as an `ERROR` node; its
        // identifiers still count as label uses. Non-case statements
        // before the first case run in the head too.
        let mut cases = Vec::new();
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for child in body.named_children(&mut cursor) {
                if child.kind() == "case_statement" {
                    let mut cc = child.walk();
                    for part in child.named_children(&mut cc) {
                        if is_statement_kind(part.kind()) {
                            continue;
                        }
                        self.emit_expr_stmt(part);
                    }
                    cases.push(child);
                } else if is_statement_kind(child.kind()) {
                    self.gen_node(child);
                    if self.current.is_none() {
                        break;
                    }
                }
            }
        }

        // Case blocks chain for fallthrough: each surviving case end
        // edges into the next case's block. Entries leave from the
        // post-discriminant point (`disc_src`), which differs from
        // `head` when the discriminant lowered to control flow.
        let disc_src = self.current.unwrap_or(head);
        let case_blocks: Vec<usize> = cases.iter().map(|_| self.new_block()).collect();
        for &cb in &case_blocks {
            self.edge(disc_src, cb);
        }
        self.break_stack.push(BreakCtx { target: join });
        for (i, case) in cases.iter().enumerate() {
            self.current = Some(case_blocks[i]);
            self.gen_case(*case);
            if let Some(t) = self.current.take() {
                // Fallthrough into the next case, or out of the switch
                // when this is the last case.
                let next = case_blocks.get(i + 1).copied().unwrap_or(join);
                self.edge(t, next);
            }
        }
        self.break_stack.pop();
        self.edge(disc_src, join); // no case matched
        self.current = Some(join);
    }

    /// Generate one `case_statement`'s statements (its children are
    /// statements directly — there is no statement_list wrapper).
    fn gen_case(&mut self, case: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let value = case.child_by_field_name("value");
        let mut cursor = case.walk();
        for child in case.named_children(&mut cursor) {
            if Some(child) == value || !is_statement_kind(child.kind()) {
                continue;
            }
            // Dead fallthrough does not stop the scan: a `goto` kills
            // the path, but a later labeled statement can revive it.
            self.gen_node(child);
        }
    }

    /// `label: stmt` — the label gets its own entry block so `goto
    /// label` lands exactly at the labeled statement. In dead code
    /// the label revives the path only when a `goto` targets it.
    fn gen_labeled(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let label = node
            .child_by_field_name("label")
            .map(|l| node_text(&l, self.source).to_string());
        let mut ic = node.walk();
        let inner = node
            .named_children(&mut ic)
            .find(|c| c.kind() != "statement_identifier");

        let lb = match self.current {
            Some(c) => {
                let lb = self.new_block();
                self.edge(c, lb);
                lb
            }
            None => {
                if !label
                    .as_ref()
                    .is_some_and(|l| self.goto_targets.contains(l.as_str()))
                {
                    return;
                }
                self.new_block()
            }
        };
        self.current = Some(lb);
        if let Some(name) = label {
            self.labels.insert(name, lb);
        }
        if let Some(inner) = inner {
            self.gen_node(inner);
        }
    }

    /// `goto label` — unconditional jump to the labeled statement's
    /// entry block; the fallthrough path dies. Forward references
    /// are resolved after the whole body is generated.
    fn gen_goto(&mut self, node: Node) {
        if let Some(c) = self.current {
            if let Some(name) = node
                .child_by_field_name("label")
                .map(|l| node_text(&l, self.source).to_string())
            {
                if let Some(&t) = self.labels.get(&name) {
                    self.edge(c, t);
                } else {
                    self.pending_gotos.push((c, name));
                }
            }
        }
        self.current = None;
    }

    /// `break` / `continue`: edge to the innermost breakable/loop
    /// target, then the fallthrough path dies. Labels are ignored.
    fn gen_jump(&mut self, node: Node) {
        if let Some(c) = self.current {
            let target = if node.kind() == "break_statement" {
                self.break_stack.last().map(|b| b.target)
            } else {
                self.loop_stack.last().map(|l| l.continue_target)
            };
            if let Some(t) = target {
                self.edge(c, t);
            }
        }
        self.current = None;
    }

    /// Local `declaration`: each declarator emits its own statement —
    /// initializer uses then the bound name as a definition. Function
    /// prototypes (`int g();`) and `typedef`s bind no variable.
    /// Lower a C++ `init_statement` (`if (init; cond)` and friends):
    /// its single child is a declaration, expression statement, alias
    /// declaration, or type definition. The first two lower normally;
    /// alias/type definitions bind nothing in the CFG.
    fn gen_init_statement(&mut self, node: Node) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "declaration" | "expression_statement" => self.gen_node(child),
                _ => {}
            }
        }
    }

    /// C++ `try { body } catch (...) { ... }`: exception edges are
    /// approximated — every block belonging to the try-body region
    /// gets an edge to each catch entry (any statement may throw and
    /// catch types are unmatched), normal try-body exits and catch
    /// exits join at the continuation block. Catch entries and the
    /// join are allocated before the body so the body's block range
    /// is contiguous; blocks created by nested constructs inside the
    /// body (including nested `try`s) are part of the region, while
    /// catch bodies lowered afterwards are not.
    fn gen_try(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut catches = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "catch_clause" => catches.push(child),
                // Ctor function-try `try : mem-init { }`: initializer
                // uses evaluate before the body.
                "field_initializer_list" => self.emit_expr_stmt(child),
                _ => {}
            }
        }
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };

        // The block live on entry holds the try body's first
        // statements when the body is straight-line (it creates no
        // blocks of its own), so it is an exception source too.
        let entry_block = self.current;
        let entries: Vec<usize> = catches.iter().map(|_| self.new_block()).collect();
        let join = self.new_block();
        let region_start = self.blocks.len();

        self.gen_node(body);
        let region_end = self.blocks.len();
        if let Some(t) = self.current.take() {
            self.edge(t, join);
        }
        for b in entry_block.into_iter().chain(region_start..region_end) {
            for &e in &entries {
                // Any statement may throw and catch types are
                // unmatched — every region → catch-entry edge is
                // error flow (X9).
                self.edge_error(b, e);
            }
        }

        for (&entry, catch) in entries.iter().zip(&catches) {
            self.current = Some(entry);
            self.gen_catch(*catch);
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
    }

    /// A C++ condition declaration (`if (T x = e)`, `while`, `for`,
    /// `switch`): unlike statement declarations the initializer sits
    /// on the `declaration` node's own `value` field (there is no
    /// `init_declarator`), so it lowers before the names bind.
    fn gen_condition_declaration(&mut self, decl: Node) {
        if let Some(value) = decl.child_by_field_name("value") {
            self.gen_expression(value);
        }
        self.gen_declaration(decl);
    }

    /// One C++ `catch` clause: parameters bind definitions at the
    /// handler entry, then the body lowers as an ordinary compound
    /// statement.
    fn gen_catch(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if let Some(params) = node.child_by_field_name("parameters") {
            self.param_defs(params);
        }
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
    }

    fn gen_declaration(&mut self, node: Node) {
        let mut cursor = node.walk();
        for declarator in node.children_by_field_name("declarator", &mut cursor) {
            self.gen_declarator(declarator);
            if self.current.is_none() {
                break;
            }
        }
    }

    /// One declarator of a local declaration: uses from the
    /// `init_declarator` value, a definition for the declared name.
    fn gen_declarator(&mut self, declarator: Node) {
        // C++ structured bindings (`auto [a, b] = ...`): every
        // identifier in the pattern binds a definition.
        let binding = if declarator.kind() == "structured_binding_declarator" {
            Some(declarator)
        } else {
            declarator
                .child_by_field_name("declarator")
                .filter(|d| d.kind() == "structured_binding_declarator")
        };
        if let Some(binding) = binding {
            self.gen_binding_declarator(declarator, binding);
            return;
        }
        // Skip function prototypes: the declarator denotes a function,
        // not a variable.
        if let Some(name_node) = declarator_name(&declarator) {
            if function_declarator_for(&name_node).is_some() {
                return;
            }
        }
        let Some(name_node) = declarator_name(&declarator) else {
            return;
        };
        let name = node_text(&name_node, self.source).to_string();
        if name.is_empty() {
            return;
        }

        // Array bound expressions (`int a[n]`, VLA) are evaluated
        // uses; they precede the initializer.
        let mut sizes = Vec::new();
        collect_array_sizes(declarator, &mut sizes);
        let size_uses: Vec<VariableUse> = sizes.iter().flat_map(|s| self.node_uses(*s)).collect();
        let size_expr_uses: Vec<ExprUse> =
            sizes.iter().flat_map(|s| self.expr_uses_of(*s)).collect();
        if !size_uses.is_empty() || !size_expr_uses.is_empty() || !self.pending_calls.is_empty() {
            self.emit(Statement {
                uses: size_uses,
                defs: vec![],
                expr_uses: size_expr_uses,

                ..Default::default()
            });
        }

        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();
        if declarator.kind() == "init_declarator" {
            if let Some(value) = declarator.child_by_field_name("value") {
                if structured_value(value) {
                    // Structured initializer lowers to real control
                    // flow / ordered statements; the declared name
                    // binds on the post-value point — or per value
                    // leaf when the initializer is a ternary/comma
                    // (`int x = c ? 1 : 2` defines `x` per arm).
                    let pos = pos_of(&name_node);
                    let def = self.def(&name, pos);
                    let emitted = Rc::new(Cell::new(0u32));
                    self.pending_result = Some((def.clone(), emitted.clone()));
                    self.gen_value_result(value);
                    self.pending_result = None;
                    if emitted.get() == 0 {
                        self.emit(Statement {
                            uses: Vec::new(),
                            defs: vec![def],

                            expr_uses: Vec::new(),

                            ..Default::default()
                        });
                    }
                    return;
                }
                let (u, d) = self.expr_parts(value);
                uses = u;
                defs = d;
                expr_uses = self.expr_uses_of(value);
            }
        }
        let pos = pos_of(&name_node);
        let mut def = self.def(&name, pos);
        // `int x = <literal|ident>`: record the summarized RHS for
        // constant propagation.
        if declarator.kind() == "init_declarator" {
            if let Some(value) = declarator.child_by_field_name("value") {
                if !structured_value(value) {
                    def.value = rhs_value(value, self.source);
                    def.rhs_is_call = is_bare_call(value);
                }
            }
        }
        // `int x;` binds without assigning: mark the definition
        // uninitialized so definite-assignment analyses do not treat
        // the declaration as an assignment (C `int x;` has no
        // implicit value, unlike Go `var x int` or JS `let x;`).
        def.uninitialized = !(declarator.kind() == "init_declarator"
            && declarator.child_by_field_name("value").is_some());
        defs.push(def);
        self.emit(Statement {
            uses,
            defs,
            expr_uses,

            ..Default::default()
        });
    }

    /// A structured-binding declarator (`auto [a, b] = value`): the
    /// initializer's uses precede one definition per pattern
    /// identifier. `declarator` is the `init_declarator` (or the bare
    /// `structured_binding_declarator`), `binding` the pattern node.
    fn gen_binding_declarator(&mut self, declarator: Node, binding: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        let mut expr_uses = Vec::new();
        let value = if declarator.kind() == "init_declarator" {
            declarator.child_by_field_name("value")
        } else {
            None
        };
        if let Some(value) = value {
            if structured_value(value) {
                // Structured RHS lowers to real control flow / ordered
                // statements; the pattern names bind on the
                // post-value point.
                self.gen_value(value);
                self.emit_binding_defs(binding);
                return;
            }
            let (u, d) = self.expr_parts(value);
            uses = u;
            defs = d;
            expr_uses = self.expr_uses_of(value);
        }
        defs.extend(self.binding_def(binding));
        self.emit(Statement {
            uses,
            defs,
            expr_uses,

            ..Default::default()
        });
    }

    /// Definitions for every name in a binding pattern, in pattern
    /// order.
    fn binding_def(&mut self, binding: Node) -> Vec<Definition> {
        let mut names = Vec::new();
        binding_names(binding, self.source, &mut names);
        names
            .into_iter()
            .map(|(name, pos)| self.def(&name, pos))
            .collect()
    }

    /// Emit the pattern bindings as a defs-only statement (used after
    /// a structured RHS lowered to control flow).
    fn emit_binding_defs(&mut self, binding: Node) {
        let defs = self.binding_def(binding);
        if !defs.is_empty() {
            self.emit(Statement {
                uses: Vec::new(),
                defs,
                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
    }

    /// Definitions for one `parameter_list`: every declarator's name
    /// is a definition; type expressions are not uses. Returns the
    /// parameter names in order for [`FunctionGraph::params`] —
    /// `<paramN>` placeholders keep positional alignment for unnamed
    /// parameters (`int f(int, int b)`). Each definition also gets an
    /// `x = x` self-summary so interprocedural summary seeds reach
    /// return expressions.
    fn param_defs(&mut self, params: Node) -> Vec<String> {
        let mut names = Vec::new();
        let mut cursor = params.walk();
        for decl in params.named_children(&mut cursor) {
            if !matches!(
                decl.kind(),
                "parameter_declaration" | "optional_parameter_declaration"
            ) {
                continue;
            }
            let name_node = decl
                .child_by_field_name("declarator")
                .and_then(|d| declarator_name(&d));
            let name = name_node
                .map(|n| node_text(&n, self.source).to_string())
                .filter(|n| !n.is_empty());
            let (Some(name_node), Some(name)) = (name_node, name) else {
                names.push(format!("<param{}>", names.len()));
                continue;
            };
            names.push(name.clone());
            // Function-pointer parameters (`int (*cb)(int)`) name a
            // variable, not a function — declarator_name already
            // resolves through the parenthesized declarator.
            let mut def = self.def(&name, pos_of(&name_node));
            def.value = Some(DefValue::Var(name));
            self.emit(Statement {
                uses: vec![],
                defs: vec![def],

                expr_uses: Vec::new(),

                ..Default::default()
            });
        }
        names
    }

    /// Variable uses in an expression subtree. Only `identifier` nodes
    /// count: type names (`type_identifier`/`primitive_type`),
    /// `field_identifier`s, `statement_identifier` labels, and
    /// declaration specifiers use distinct node kinds and are skipped.
    /// Call records are gathered alongside for [`Statement::calls`].
    fn node_uses(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, &mut out);
        collect_calls(node, self.source, &mut self.pending_calls);
        out
    }
}

/// Collect the `size` expressions of `array_declarator`s in a
/// declarator chain (`int a[n]`, `int a[2][m]`, `int (*p)[k]`).
/// Function declarators and their parameter lists are a different
/// scope and are not descended into; `[*]` inferred sizes and
/// initializer values contribute nothing here.
fn collect_array_sizes<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "array_declarator" => {
            if let Some(size) = node.child_by_field_name("size") {
                if size.is_named() {
                    out.push(size);
                }
            }
            if let Some(d) = node.child_by_field_name("declarator") {
                collect_array_sizes(d, out);
            }
            return;
        }
        "init_declarator" => {
            if let Some(d) = node.child_by_field_name("declarator") {
                collect_array_sizes(d, out);
            }
            return;
        }
        "function_declarator" | "parameter_declaration" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_array_sizes(child, out);
    }
}

/// `&&`/`||` operator token of a `binary_expression`, if it is a
/// logical operator (other binary operators stay flat).
fn logical_operator(node: Node) -> Option<&'static str> {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "&&" => return Some("&&"),
            "||" => return Some("||"),
            _ => {}
        }
    }
    None
}

/// Whether a `unary_expression` is logical negation `!` (other
/// unary operators — `-`, `~`, `*`, `&`, `++`, `--` — are not).
fn is_logical_not(node: Node) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "!" {
            return true;
        }
    }
    false
}

/// First named child of `node`, if any.
fn first_named_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    let child = node.named_children(&mut cursor).next();
    child
}

/// Flip a comparison operator text when the variable sits on the
/// right side of the condition (`end > var` → `var < end`). Non-
/// comparison operators pass through unchanged and are rejected by
/// the direction match.
fn flip_cmp_text(op: &str) -> &str {
    match op {
        "<" => ">",
        "<=" => ">=",
        ">" => "<",
        ">=" => "<=",
        _ => op,
    }
}

/// Strip `parenthesized_expression` wrappers.
fn unparen(mut node: Node) -> Node {
    while node.kind() == "parenthesized_expression" {
        match first_named_child(node) {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// The condition expression inside a `condition_clause` (C++
/// `if (init; cond)`), or `node` itself otherwise; parentheses are
/// left for [`rhs_value`] to unwrap.
fn cond_inner(node: Node) -> Option<Node> {
    match node.kind() {
        "condition_clause" => node.child_by_field_name("value"),
        _ => Some(node),
    }
}

/// Whether [`CfgBuilder::gen_cond`] lowers `node` to a single-block
/// decision — exactly `edge(c, tt); edge(c, ft)` from the entry
/// block. Parentheses and `condition_clause`s are transparent; `!`
/// preserves the shape iff its operand does; `&&`/`||`/`?:` split
/// into intermediate blocks and return `false`.
fn single_block_cond(node: Node) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    let Some(n) = cond_inner(node) else {
        return false;
    };
    let n = unparen(n);
    match n.kind() {
        "conditional_expression" => false,
        "binary_expression" => logical_operator(n).is_none(),
        "unary_expression" if is_logical_not(n) => n
            .child_by_field_name("argument")
            .is_some_and(single_block_cond),
        _ => true,
    }
}

/// Whether `node` is a short-circuiting expression spine — `&&`,
/// `||`, `?:`, or `!` over one — looking through parentheses.
/// These skip operand evaluation, so value positions give them real
/// control flow; other operators evaluate both sides anyway.
fn short_circuit_value(node: Node) -> bool {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return false;
    }
    let n = unparen(node);
    match n.kind() {
        "unary_expression" if is_logical_not(n) => n
            .child_by_field_name("argument")
            .is_some_and(short_circuit_value),
        "binary_expression" => matches!(logical_operator(n), Some("&&") | Some("||")),
        "conditional_expression" => true,
        _ => false,
    }
}

/// Whether a value-position expression has real control-flow
/// structure: top-level comma sequencing, a GNU statement
/// expression `({ ... })`, or a short-circuit operator spine
/// (looking through parentheses).
fn structured_value(node: Node) -> bool {
    let n = unparen(node);
    n.kind() == "comma_expression" || n.kind() == "compound_statement" || short_circuit_value(n)
}

/// Node kinds that can appear as statements (or statement containers)
/// inside a compound statement, `if`/`for`/`while` bodies, `case`
/// bodies, and preprocessor branches.
fn is_statement_kind(kind: &str) -> bool {
    matches!(
        kind,
        "compound_statement"
            | "declaration_list"
            | "expression_statement"
            | "declaration"
            | "return_statement"
            | "if_statement"
            | "for_statement"
            | "while_statement"
            | "do_statement"
            | "switch_statement"
            | "break_statement"
            | "continue_statement"
            | "case_statement"
            | "labeled_statement"
            | "goto_statement"
            | "attributed_statement"
            | "else_clause"
            // C++-only statement kinds (inert for C inputs).
            | "for_range_loop"
            | "try_statement"
            | "catch_clause"
            | "throw_statement"
            | "co_return_statement"
            | "preproc_if"
            | "preproc_ifdef"
            | "preproc_elif"
            | "preproc_elifdef"
            | "preproc_else"
    )
}

/// Collect every `goto` target label in a function body so dead-code
/// labels know whether they revive the path. Nested
/// `function_definition`s are separate scopes and are skipped.
fn collect_goto_targets(node: Node, source: &str, out: &mut HashSet<String>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "goto_statement" {
        if let Some(l) = node.child_by_field_name("label") {
            out.insert(node_text(&l, source).to_string());
        }
        return;
    }
    if node.kind() == "function_definition" {
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_goto_targets(child, source, out);
    }
}

/// Every name bound by a declarator subtree: `identifier`s under
/// declarator wrappers (`reference_declarator`, `pointer_declarator`,
/// `parenthesized_declarator`, `structured_binding_declarator`, ...)
/// and every pattern identifier inside a structured binding.
/// `init_declarator`s contribute only their declarator side;
/// function declarators and parameter lists are a different scope
/// and are not descended into. Used for C++ range-`for` loop
/// bindings (`for (auto [a, b] : v)`).
fn binding_names(node: Node, source: &str, out: &mut Vec<(String, SourcePos)>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" => {
            out.push((node_text(&node, source).to_string(), pos_of(&node)));
            return;
        }
        "init_declarator" => {
            if let Some(d) = node.child_by_field_name("declarator") {
                binding_names(d, source, out);
            }
            return;
        }
        "function_declarator"
        | "function_definition"
        | "parameter_declaration"
        | "parameter_list"
        | "field_declaration_list" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        binding_names(child, source, out);
    }
}

/// Variables a nested `function_definition` (GNU C nested function)
/// reads from enclosing scopes: uses in its own graph with no
/// reaching definition inside it (parameters and locals are local to
/// the nested function). Mirrors the Rust closure-capture rule.
fn nested_def_capture_uses(func: Node, source: &str) -> Vec<VariableUse> {
    let graph = build_function(source, func);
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

/// Collect variable-use positions from an expression subtree.
fn collect_uses(node: Node, source: &str, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "identifier" {
        out.push(VariableUse {
            variable: node_text(&node, source).to_string(),
            pos: pos_of(&node),
        });
        return;
    }
    // C++ lambdas lower to their own graphs; their free variables and
    // capture-specifier reads are uses of the enclosing scope, and
    // the body is not descended into here.
    if node.kind() == "lambda_expression" {
        out.extend(lambda_capture_uses(node, source));
        return;
    }
    // Type-descriptor subtrees (`cast_expression` types,
    // `sizeof(type)`, declaration specifiers) never contain plain
    // `identifier` uses worth modeling; `statement_identifier` and
    // `field_identifier` are distinct kinds and are skipped by the
    // `identifier` match above.
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_uses(child, source, out);
    }
}

/// Collect uses and identifier-target bindings from an expression
/// subtree, descending into nested `assignment_expression`,
/// `update_expression`, and `comma_expression` nodes so assignments
/// in value position (conditions, call arguments, initializers)
/// still bind definitions. `bindings` collects `(name, pos)` pairs
/// for plain-identifier targets; the caller turns them into
/// [`Definition`]s. Ordering inside the flattened statement is not
/// modeled — the same approximation as top-level assignments.
fn collect_expr_parts(
    node: Node,
    source: &str,
    uses: &mut Vec<VariableUse>,
    bindings: &mut Vec<(String, SourcePos)>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" => {
            uses.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        "assignment_expression" => {
            let reads_target = node
                .child_by_field_name("operator")
                .is_some_and(|op| node_text(&op, source) != "=");
            if let Some(right) = node.child_by_field_name("right") {
                collect_expr_parts(right, source, uses, bindings);
            }
            if let Some(left) = node.child_by_field_name("left") {
                collect_target_parts(left, reads_target, source, uses, bindings);
            }
            return;
        }
        "update_expression" => {
            if let Some(arg) = node.child_by_field_name("argument") {
                collect_target_parts(arg, true, source, uses, bindings);
            }
            return;
        }
        "comma_expression" => {
            for field in ["left", "right"] {
                if let Some(part) = node.child_by_field_name(field) {
                    collect_expr_parts(part, source, uses, bindings);
                }
            }
            return;
        }
        // C++ lambdas bind nothing in the enclosing scope; their
        // capture reads contribute uses (see `collect_uses`).
        "lambda_expression" => {
            uses.extend(lambda_capture_uses(node, source));
            return;
        }
        "comment" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_expr_parts(child, source, uses, bindings);
    }
}

/// Uses and bindings for one assignment/update target inside an
/// expression: an identifier binds a definition (and is also a use
/// when the target is read first, e.g. op-assign and `++`/`--`);
/// other target shapes (`*p`, `s.f`, `a[i]`) evaluate as uses.
fn collect_target_parts(
    node: Node,
    reads_target: bool,
    source: &str,
    uses: &mut Vec<VariableUse>,
    bindings: &mut Vec<(String, SourcePos)>,
) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "identifier" {
        let name = node_text(&node, source).to_string();
        let pos = pos_of(&node);
        if reads_target {
            uses.push(VariableUse {
                variable: name.clone(),
                pos,
            });
        }
        bindings.push((name, pos));
    } else {
        collect_expr_parts(node, source, uses, bindings);
    }
}

/// Collect compound subexpressions (`binary_expression`,
/// `unary_expression`) that summarize to [`Expr`]s — the
/// [`ExprUse`] counterpart of [`collect_expr_parts`]. Expressions
/// inside nested function definitions and comments are skipped;
/// short-circuit operators lower through `gen_cond` to their
/// operands instead.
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
        "function_definition" | "lambda_expression" => return,
        k if k.contains("comment") => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_expr_uses(child, source, out);
    }
}

/// Summarize an assignment/initializer right-hand side for constant
/// propagation: literals become [`DefValue::Const`], bare identifiers
/// become [`DefValue::Var`] copies, parenthesized expressions unwrap,
/// unary `-`/`+` on integer literals negates; everything else (calls,
/// floats, `sizeof`, casts) is `None`.
/// `true` when `node` is exactly one call expression — the `x = f()`
/// shape, shared by C and C++ (which reuse this lowering). Casts
/// (`(T) f()`), `-f()`, `f() + 1`, and every other wrapper stay
/// `false`. Feeds [`Definition::rhs_is_call`] for the
/// interprocedural constant-propagation consumer (AUDIT-DF-006).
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
        "number_literal" => {
            c_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i)))
        }
        "char_literal" | "character" | "string_literal" => {
            let text = node_text(&node, source);
            let quote = text.chars().next()?;
            if quote != '"' && quote != '\'' {
                return None;
            }
            let inner = text
                .strip_prefix(quote)
                .and_then(|t| t.strip_suffix(quote))
                .unwrap_or(text);
            Some(DefValue::Const(ConstValue::Str(inner.to_string())))
        }
        "true" => Some(DefValue::Const(ConstValue::Bool(true))),
        "false" => Some(DefValue::Const(ConstValue::Bool(false))),
        // Shared with the C++ lowering: `null`/`nullptr` are keyword
        // literals in both grammars (`NULL` stays an identifier).
        "null" | "nullptr" => Some(DefValue::Const(ConstValue::Null)),
        "identifier" => Some(DefValue::Var(node_text(&node, source).to_string())),
        "unary_expression" => unary_def_value(node, source),
        "binary_expression" => binary_def_value(node, source),
        _ => None,
    }
}

/// Summarize a binary-operator node into [`DefValue::Expr`] when both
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
/// (bitwise, shifts, `in`, `is`, `instanceof`, ...) return `None`.
/// Map a compound-assignment operator token (`+=`, `-=`, ...) to the
/// [`BinOp`] spelling of `x <op> e`; operators without an `Expr`
/// spelling (`&=`, `|=`, `^=`, `<<=`, `>>=`) return `None`.
fn compound_assign_op(text: &str) -> Option<BinOp> {
    Some(match text {
        "+=" => BinOp::Add,
        "-=" => BinOp::Sub,
        "*=" => BinOp::Mul,
        "/=" => BinOp::Div,
        "%=" => BinOp::Rem,
        _ => return None,
    })
}

/// `true` when `expr` mentions `var` — used by the while-induction
/// recognizer to reject updates followed by in-block uses.
fn expr_has_var(expr: &Expr, var: &str) -> bool {
    match expr {
        Expr::Var(v) => v == var,
        Expr::Unary { expr, .. } => expr_has_var(expr, var),
        Expr::Binary { lhs, rhs, .. } => expr_has_var(lhs, var) || expr_has_var(rhs, var),
        _ => false,
    }
}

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

/// Summarize an expression for call arguments, receivers, and return
/// operands: the [`rhs_value`] leaf summary converted to an [`Expr`]
/// tree; `None` for unsummarizable expressions.
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    rhs_value(node, source).map(def_to_expr)
}

/// Build a [`CallRecord`] for a `call_expression` node. A
/// `field_expression` callee (`a.f(...)`, `a->f(...)`) is a method
/// call whose receiver is summarized separately; every other callee
/// form (`f(...)`, `ns::f(...)`, `(*fp)(...)`, template calls) is a
/// path call. Arguments keep positional alignment:
/// unsummarizable arguments record `None`.
fn call_record(node: Node, source: &str) -> Option<CallRecord> {
    let func = node.child_by_field_name("function")?;
    let method = func.kind() == "field_expression";
    let receiver = if method {
        func.child_by_field_name("argument")
            .and_then(|a| expr_summary(a, source))
    } else {
        None
    };
    let mut callee = node_text(&func, source).to_string();
    // `f<int>(x)` / `a.f<T>(x)`: drop the template argument list so
    // the callee leaf matches the declared name.
    if func.kind().contains("template") {
        if let Some(i) = callee.find('<') {
            callee.truncate(i);
        }
    }
    let mut args = Vec::new();
    if let Some(arglist) = node.child_by_field_name("arguments") {
        for arg in arglist.named_children(&mut arglist.walk()) {
            args.push(expr_summary(arg, source));
        }
    }
    Some(CallRecord {
        callee,
        method,
        receiver,
        args,
        pos: pos_of(&node),
    })
}

/// Collect [`CallRecord`]s from an expression subtree: every
/// `call_expression` node contributes one record, and the walk
/// descends into it so nested calls (arguments, receivers) are
/// recorded separately. Lambda bodies, nested `function_definition`s
/// (GNU C), and function declarators are separate scopes and are not
/// descended into.
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallRecord>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "call_expression" => {
            if let Some(rec) = call_record(node, source) {
                out.push(rec);
            }
        }
        "lambda_expression" | "function_definition" | "function_declarator" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

/// `-x`/`!x`/`+x` summaries: integer-literal negation stays a
/// [`DefValue::Const`] fast path; general operands become
/// [`DefValue::Expr`] trees evaluated during constant propagation.
fn unary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let op = node.child_by_field_name("operator")?;
    let arg = node.child_by_field_name("argument")?;
    let op_text = node_text(&op, source);
    let mut inner = arg;
    while inner.kind() == "parenthesized_expression" {
        inner = inner.named_children(&mut inner.walk()).next()?;
    }
    if inner.kind() == "number_literal" && matches!(op_text, "-" | "+") {
        let sign: i64 = if op_text == "-" { -1 } else { 1 };
        return c_int(node_text(&inner, source))
            .map(|i| DefValue::Const(ConstValue::Int(sign * i)));
    }
    let unop = match op_text {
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

/// Parse a C `number_literal` as `i64`: decimal, `0x` hex, `0b`
/// binary, and leading-`0` octal; `_` separators (C23) and `u`/`l`
/// suffixes are stripped. Floats, hex floats, imaginary literals, and
/// out-of-range values return `None`.
fn c_int(text: &str) -> Option<i64> {
    let mut t = text.replace('_', "");
    // Strip trailing u/l suffix combinations (`5u`, `5UL`, `5ll`).
    loop {
        let lower = t.to_ascii_lowercase();
        let stripped = lower
            .strip_suffix('l')
            .or_else(|| lower.strip_suffix('u'))
            .map(|_| ());
        match stripped {
            Some(()) => {
                // Remove one trailing u/l char from the original.
                let byte_len = t.len();
                t.truncate(byte_len - 1);
            }
            None => break,
        }
    }
    let lower = t.to_ascii_lowercase();
    if lower.contains(['.', 'e', 'p', 'i']) {
        return None;
    }
    let (radix, digits) = if let Some(h) = lower.strip_prefix("0x") {
        (16, h)
    } else if let Some(b) = lower.strip_prefix("0b") {
        (2, b)
    } else if lower.len() > 1 && lower.starts_with('0') {
        (8, &lower[1..])
    } else {
        (10, lower.as_str())
    };
    if digits.is_empty() {
        return None;
    }
    i64::from_str_radix(digits, radix).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{dead_stores, liveness, reaching_definitions};

    fn fixture(rel: &str) -> PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/c-sample")
            .join(rel)
    }

    fn parse_str(src: &str) -> CFile {
        CFile::parse_str(PathBuf::from("t.c"), src.to_string())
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
    fn case_range_end_counts_as_use() {
        let f = parse_str(
            "int f(int x) {\n\tswitch (x) {\n\tcase LO ... HI:\n\t\treturn 1;\n\t}\n\treturn 0;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `LO ... HI` parses with `HI` inside an ERROR node; both
        // endpoints still count as case-label uses.
        let uses = all_uses(g);
        assert!(uses.contains(&"LO"), "uses: {uses:?}");
        assert!(uses.contains(&"HI"), "uses: {uses:?}");
    }

    #[test]
    fn extracts_graphs_for_fixture_functions() {
        let f = CFile::parse(&fixture("src/transform.c")).unwrap();
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 1);
        assert_eq!(graphs[0].name, "transform_record");
        for b in &graphs[0].blocks {
            for &s in &b.successors {
                assert!(s < graphs[0].blocks.len());
            }
        }
    }

    #[test]
    fn params_become_entry_defs() {
        let src = "int add(int a, int *p, char *s[]) { return a; }\nconst char *dup(const char *s) { return s; }\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "add");
        let defs = all_defs(g);
        for v in ["a", "p", "s"] {
            assert!(defs.contains(&v), "missing param def {v}");
        }
        // Pointer-returning declarator: params still bind (regression —
        // `parameters` lives on the inner function_declarator).
        let g = graph_for(&graphs, "dup");
        assert!(all_defs(g).contains(&"s"));
    }

    #[test]
    fn declarations_assignments_and_updates() {
        let src = r#"
int f(int x) {
    int a = x + 1, *p = &a;
    a = 2;
    a += p != 0;
    a++;
    --a;
    return a;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["a", "p"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"x"));
        assert!(uses.contains(&"a")); // &a initializer and a += / a++
        assert!(uses.contains(&"p")); // p != 0
    }

    #[test]
    fn nested_assignment_in_condition_binds_definition() {
        let src = r#"
int f(void) {
    int c = 0;
    while ((c = getc()) != EOF) {
        putchar(c);
    }
    return c;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `c` is defined by the declaration (row 2) and by the nested
        // assignment in the while condition (row 3).
        let c_def_rows: Vec<usize> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "c")
            .map(|d| d.pos.row)
            .collect();
        assert!(c_def_rows.contains(&2), "decl def: {c_def_rows:?}");
        assert!(c_def_rows.contains(&3), "nested-assign def: {c_def_rows:?}");
        // The `c` use in `putchar(c)` (row 4) is reached by the
        // condition's assignment def.
        let results = reaching_definitions(g);
        let reach = results
            .iter()
            .find(|r| r.variable == "c" && r.use_pos.row == 4)
            .expect("use of c in putchar(c)");
        assert!(reach.reaching.iter().any(|d| d.pos.row == 3));
    }

    #[test]
    fn function_prototype_declaration_binds_nothing() {
        let src = "int f(void) { int g(void); int x = 1; return x; }\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"x"));
        assert!(!defs.contains(&"g"));
    }

    #[test]
    fn if_else_produces_join_block() {
        let src = r#"
int f(int x) {
    int a = 0;
    if (x > 0) { a = 1; } else if (x < 0) { a = -1; } else { a = 2; }
    return a;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        let cond_uses: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .filter(|u| u.variable == "x")
            .collect();
        assert!(cond_uses.len() >= 2); // x > 0 and x < 0
    }

    #[test]
    fn for_while_do_loops_have_back_edges() {
        let src = r#"
int f(int n) {
    int sum = 0;
    for (int i = 0; i < n; i++) { sum += i; }
    while (sum > 100) { sum--; }
    do { sum++; } while (sum < 0);
    return sum;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["sum", "i"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        assert!(g
            .blocks
            .iter()
            .any(|b| { b.successors.iter().any(|&s| s <= b.id) }));
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn switch_models_fallthrough_and_default() {
        let src = r#"
int f(int x) {
    int a = 0;
    switch (x) {
    case 1:
        a = 10;
    case 2:
    default:
        a += 1;
        break;
    }
    return a;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // case 1 falls through into the default body: `a += 1` is
        // reachable from the `a = 10` assignment's block.
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        let uses = all_uses(g);
        assert!(uses.contains(&"x")); // switch condition and case values
    }

    #[test]
    fn break_and_continue_target_loops() {
        let src = r#"
int f(int n) {
    int i = 0;
    while (1) {
        if (i >= n) { break; }
        i++;
        continue;
    }
    return i;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let sinks: Vec<_> = g
            .blocks
            .iter()
            .filter(|b| b.successors.is_empty())
            .collect();
        assert!(!sinks.is_empty());
        assert!(g
            .blocks
            .iter()
            .any(|b| { b.successors.iter().any(|&s| s < b.id) }));
    }

    /// Reaching definitions at the use of `var` on `use_row`: the rows
    /// of the definitions that may reach it.
    fn reaching_rows(g: &FunctionGraph, var: &str, use_row: usize) -> Vec<usize> {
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
    fn goto_jumps_over_dead_code() {
        let src = r#"
int f(int x) {
    int a = 0;
    goto skip;
    a = 1;
skip:
    return a;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `goto skip` makes `a = 1` (row 4) unreachable: only the
        // `int a = 0` def (row 2) reaches `return a` (row 6). With
        // goto ignored, both defs reach.
        assert_eq!(reaching_rows(g, "a", 6), vec![2]);
    }

    #[test]
    fn dead_code_label_revives_only_when_goto_targeted() {
        let src = r#"
int f(int x) {
    goto end;
dead:
    x = 1;
end:
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `end:` is goto-targeted so `return x` stays reachable; the
        // untargeted `dead:` label does not revive, so `x = 1`
        // (row 4) is never emitted — only the parameter def reaches.
        assert_eq!(reaching_rows(g, "x", 6), vec![1]);
    }

    #[test]
    fn backward_goto_creates_back_edge() {
        let src = r#"
int f(void) {
    int i = 0;
top:
    i++;
    if (i < 3) goto top;
    return i;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // The backward `goto top` edges to an earlier block.
        assert!(g
            .blocks
            .iter()
            .any(|b| { b.successors.iter().any(|&s| s < b.id) }));
        assert!(!reaching_definitions(g).is_empty());
    }

    #[test]
    fn preproc_conditionals_descend_unconditionally() {
        let src = r#"
int f(int x) {
#ifdef FOO
    x = 1;
#else
    x = 2;
#endif
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert_eq!(defs.iter().filter(|&&d| d == "x").count(), 3); // param + 2 branches
    }

    #[test]
    fn dead_stores_and_liveness_on_c_cfg() {
        let src = "int f(void) {\n    int a = 1;\n    int b = 2;\n    return b;\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let stores = dead_stores(g);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].variable, "a");
        assert!(!liveness(g).is_empty());
    }

    #[test]
    fn graphs_carry_enclosing_preproc_variant() {
        let f = parse_str(
            "#ifdef LINUX_ONLY\nint f(void) {\n    return 0;\n}\n#endif\nint g(void) {\n    return 1;\n}\n",
        );
        let graphs = function_graphs_with_variants(&f);
        assert_eq!(graphs.len(), 2);
        let f_graph = graphs.iter().find(|(g, _)| g.name == "f").unwrap();
        assert!(f_graph.1.features.contains("LINUX_ONLY"));
        let g_graph = graphs.iter().find(|(g, _)| g.name == "g").unwrap();
        assert!(g_graph.1.is_agnostic());
    }

    #[test]
    fn graphs_with_defines_resolve_preproc_atoms() {
        let f = parse_str(
            "#ifdef LINUX_ONLY\nint f(void) {\n    return 0;\n}\n#endif\nint g(void) {\n    return 1;\n}\n",
        );
        let defines = std::collections::BTreeSet::from(["LINUX_ONLY".to_string()]);
        let graphs = function_graphs_with_defines(&f, &defines);
        assert_eq!(graphs.len(), 2);
        let f_graph = graphs.iter().find(|(g, _)| g.name == "f").unwrap();
        assert!(f_graph.1.is_agnostic());
        let g_graph = graphs.iter().find(|(g, _)| g.name == "g").unwrap();
        assert!(g_graph.1.is_agnostic());

        // A different define set leaves the atom in place.
        let defines = std::collections::BTreeSet::from(["OTHER".to_string()]);
        let graphs = function_graphs_with_defines(&f, &defines);
        let f_graph = graphs.iter().find(|(g, _)| g.name == "f").unwrap();
        assert!(f_graph.1.features.contains("LINUX_ONLY"));
    }

    #[test]
    fn nested_function_gets_own_graph() {
        let src =
            "int outer(int x) {\n    int inner(int y) { return y + 1; }\n    return inner(x);\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        // The outer body skips the nested definition; `inner(x)` is a
        // use of `inner` and `x`.
        let outer = graph_for(&graphs, "outer");
        let uses = all_uses(outer);
        assert!(uses.contains(&"inner"));
        assert!(uses.contains(&"x"));
    }

    #[test]
    fn nested_function_free_vars_are_capture_uses() {
        // GNU C nested functions can read enclosing locals: `y` is a
        // capture use of `outer`, so `x`'s definition is not dead.
        let src = "int outer(void) {\n    int x = 1;\n    int inner(void) { return x + y; }\n    return inner();\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let outer = graph_for(&graphs, "outer");
        let uses = all_uses(outer);
        assert!(uses.contains(&"x"), "uses: {uses:?}");
        assert!(uses.contains(&"y"), "uses: {uses:?}");
        assert!(dead_stores(outer).is_empty());
    }

    /// First block whose statements use `var`.
    fn block_using(g: &FunctionGraph, var: &str) -> usize {
        g.blocks
            .iter()
            .position(|b| {
                b.statements
                    .iter()
                    .any(|s| s.uses.iter().any(|u| u.variable == var))
            })
            .unwrap_or_else(|| panic!("no block uses {var}"))
    }

    /// First block whose statements define `var` on source `row`.
    fn block_defining_row(g: &FunctionGraph, var: &str, row: usize) -> usize {
        g.blocks
            .iter()
            .position(|b| {
                b.statements
                    .iter()
                    .any(|s| s.defs.iter().any(|d| d.variable == var && d.pos.row == row))
            })
            .unwrap_or_else(|| panic!("no block defines {var} on row {row}"))
    }

    #[test]
    fn and_condition_short_circuits_right_operand() {
        let src = r#"
int f(int la, int lb) {
    int x = 0;
    if (la && lb) { x = 1; }
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        let then_blk = block_defining_row(g, "x", 3);
        // `lb` is evaluated in its own block, reached only from `la`'s
        // truthy edge; `la`'s falsy edge bypasses it to the join.
        assert_ne!(a_blk, b_blk);
        assert!(g.blocks[a_blk].successors.contains(&b_blk));
        assert!(g.blocks[b_blk].successors.contains(&then_blk));
        // `x = 1` is not a direct successor of the `la` block.
        assert!(!g.blocks[a_blk].successors.contains(&then_blk));
    }

    #[test]
    fn or_condition_short_circuits_to_then() {
        let src = r#"
int f(int la, int lb) {
    int x = 0;
    if (la || lb) { x = 1; }
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        let then_blk = block_defining_row(g, "x", 3);
        assert_ne!(a_blk, b_blk);
        // `la` true skips `lb` entirely: the then-block is a direct
        // successor of the `la` block.
        assert!(g.blocks[a_blk].successors.contains(&then_blk));
        assert!(g.blocks[a_blk].successors.contains(&b_blk));
    }

    #[test]
    fn negated_and_condition_swaps_targets() {
        let src = r#"
int f(int la, int lb) {
    int x = 0;
    if (!(la && lb)) { x = 1; }
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let a_blk = block_using(g, "la");
        let then_blk = block_defining_row(g, "x", 3);
        // `la` false makes `!(la && lb)` true: the then-block is a
        // direct successor of the `la` block (opposite of plain &&).
        assert!(g.blocks[a_blk].successors.contains(&then_blk));
    }

    #[test]
    fn ternary_condition_evaluates_both_arms() {
        let src = r#"
int f(int lc, int la, int lb) {
    int x = 0;
    if (lc ? la : lb) { x = 1; }
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let c_blk = block_using(g, "lc");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        let then_blk = block_defining_row(g, "x", 3);
        // The condition picks the arm; each arm's truthiness reaches
        // the then-block.
        assert_ne!(c_blk, a_blk);
        assert_ne!(a_blk, b_blk);
        assert_eq!(g.blocks[c_blk].successors.len(), 2);
        assert!(g.blocks[c_blk].successors.contains(&a_blk));
        assert!(g.blocks[c_blk].successors.contains(&b_blk));
        assert!(g.blocks[a_blk].successors.contains(&then_blk));
        assert!(g.blocks[b_blk].successors.contains(&then_blk));
    }

    #[test]
    fn while_condition_short_circuits() {
        let src = r#"
int f(int la, int lb) {
    int i = 0;
    while (la && lb) { i++; }
    return i;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        assert_ne!(a_blk, b_blk);
        assert!(g.blocks[a_blk].successors.contains(&b_blk));
        // Back edge: the `lb` block loops the body back to `la`.
        assert!(g.blocks[b_blk].successors.iter().any(|&s| s <= b_blk));
    }

    #[test]
    fn logical_operators_in_value_position_split() {
        let src = r#"
int f(int la, int lb) {
    int x = la && lb;
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // Initializer is a value position: `lb` is only evaluated when
        // `la` is true, so the uses land in different blocks and both
        // outcomes converge on the block defining `x`.
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        let x_blk = block_defining_row(g, "x", 2);
        assert_ne!(a_blk, b_blk);
        assert!(g.blocks[a_blk].successors.contains(&b_blk));
        assert!(g.blocks[a_blk].successors.contains(&x_blk));
        assert!(g.blocks[b_blk].successors.contains(&x_blk));
    }

    #[test]
    fn ternary_in_value_position_evaluates_only_taken_arm() {
        let src = r#"
int f(int lc, int la, int lb) {
    int x = lc ? la : lb;
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let c_blk = block_using(g, "lc");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        assert_ne!(a_blk, b_blk);
        assert!(g.blocks[c_blk].successors.contains(&a_blk));
        assert!(g.blocks[c_blk].successors.contains(&b_blk));
        // The binding distributes to each arm: `x` is defined in both
        // arm blocks with that arm's `DefValue` (`Var("la")` /
        // `Var("lb")`), and both arms converge on a shared join.
        let x_defs: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "x")
            .collect();
        assert_eq!(x_defs.len(), 2);
        let def_blocks: Vec<usize> = g
            .blocks
            .iter()
            .filter(|b| {
                b.statements
                    .iter()
                    .flat_map(|s| s.defs.iter())
                    .any(|d| d.variable == "x")
            })
            .map(|b| b.id)
            .collect();
        assert!(def_blocks.contains(&a_blk));
        assert!(def_blocks.contains(&b_blk));
        // Both arm exits reach a common successor (the join).
        let a_succ: HashSet<usize> = g.blocks[a_blk].successors.iter().copied().collect();
        let b_succ: HashSet<usize> = g.blocks[b_blk].successors.iter().copied().collect();
        assert!(!a_succ.is_disjoint(&b_succ));
    }

    /// `int x = c ? 1 : 2` distributes the binding to each arm, so
    /// interval analysis sees `x ∈ [1, 2]` instead of `Top`.
    #[test]
    fn ternary_binds_per_arm_values() {
        use strata_core::dataflow::interval_analysis;

        let src = r#"
int f(int c) {
    int x = c ? 1 : 2;
    int y = x + 1;
    return y;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let facts = interval_analysis(g);
        let x_use = facts
            .iter()
            .find(|f| f.variable == "x")
            .expect("expected interval fact for x");
        assert_eq!((x_use.lo, x_use.hi), (Some(1), Some(2)));
    }

    #[test]
    fn comma_expression_in_value_position_orders_operands() {
        let src = r#"
int f(int a) {
    int x = (a = 1, a);
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // `a = 1` binds before the second operand reads `a`, so the
        // parameter definition (row 1) does not reach that use.
        let rows = reaching_rows(g, "a", 2);
        assert!(rows.contains(&2));
        assert!(!rows.contains(&1));
    }

    #[test]
    fn switch_discriminant_short_circuits() {
        let src = r#"
int f(int la, int lb) {
    int x = 0;
    switch (la && lb) {
    case 1: x = 1; break;
    default: x = 2;
    }
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let a_blk = block_using(g, "la");
        let b_blk = block_using(g, "lb");
        assert_ne!(a_blk, b_blk);
        assert!(g.blocks[a_blk].successors.contains(&b_blk));
    }

    #[test]
    fn gnu_statement_expression_lowers_inner_statements() {
        let src = r#"
int f(int a) {
    int x = ({ int t = a + 1; t * 2; });
    return x;
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // The inner declaration binds `t` and the inner statements
        // lower in order: the `t * 2` use on row 2 sees the `t = ..`
        // definition (also row 2), which a flattened single
        // statement could not express.
        block_defining_row(g, "t", 2);
        let rows = reaching_rows(g, "t", 2);
        assert!(rows.contains(&2), "reaching defs for t: {rows:?}");
        block_using(g, "a");
        block_defining_row(g, "x", 2);
    }

    #[test]
    fn array_bound_expressions_are_uses() {
        let src = r#"
int f(int n) {
    int a[n];
    int b[3];
    int c[2][n];
    return a[0];
}
"#;
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // VLA bounds `n` (rows 2 and 4) are uses reaching the `n`
        // parameter def; the constant bound `3` contributes nothing.
        let n_uses: Vec<_> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.uses.iter())
            .filter(|u| u.variable == "n")
            .map(|u| u.pos.row)
            .collect();
        assert_eq!(n_uses, vec![2, 4]);
        assert!(all_defs(g).contains(&"a") && all_defs(g).contains(&"c"));
    }

    #[test]
    fn constant_values_recorded_and_propagated() {
        use strata_core::dataflow::constant_propagation;
        let f = parse_str(
            "int f(void) {\n\
            \tint x = 5;\n\
            \tint y = x;\n\
            \tint z = x + 1;\n\
            \tint n = -3;\n\
            \tint c = 010;\n\
            \treturn x + y + z + n + c;\n\
            }\n",
        );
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
        // `010` is octal for 8.
        assert_eq!(def_value("c"), Some(DefValue::Const(ConstValue::Int(8))));

        let facts = constant_propagation(&g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("n"), Some(&&ConstValue::Int(-3)));
        assert_eq!(by_var.get("c"), Some(&&ConstValue::Int(8)));
        assert_eq!(by_var.get("z"), Some(&&ConstValue::Int(6)));
    }

    /// `nullptr` lowers to `ConstValue::Null` so `null-analysis` can
    /// prove definitely-null uses (roadmap 2D/D6 item 4). The C/C++
    /// lowering is shared, so this covers both frontends.
    #[test]
    fn nullptr_literal_records_null_value() {
        let f = parse_str(
            "void *f(void) {\n\
            \tvoid *p = nullptr;\n\
            \treturn p;\n\
            }\n",
        );
        let g = function_graphs(&f).remove(0);
        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("p"), Some(DefValue::Const(ConstValue::Null)));
    }

    #[test]
    fn records_compound_expression_uses() {
        use strata_core::dataflow::available_expressions;

        let f = parse_str(
            "int f(int a, int b) {\n\
            \tint x = a + b;\n\
            \tif (a + b > 0) {\n\
            \t\tg(a + b);\n\
            \t}\n\
            \treturn a * b;\n\
            }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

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

        let results = available_expressions(g);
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

    /// `if`/`while`/`do-while` conditions record [`BranchGuard`]s on
    /// every leaf decision edge `gen_cond` emits — including inside
    /// `&&`/`||`/`?:` subconditions. Integer-zero conditions prune
    /// via `guard_is_false`, and `branch_pruning` reports the
    /// statically-dead edges.
    #[test]
    fn records_branch_guards_and_prunes_dead_edges() {
        use strata_core::dataflow::branch_pruning;

        let f = parse_str(
            "int f(int x) {\n\
             \x20int flag = 0;\n\
             \x20int n = 0;\n\
             \x20if (flag) { n = 1; }\n\
             \x20while (flag) { n = 2; }\n\
             \x20do { n++; } while (flag);\n\
             \x20if (!flag) { n = 4; }\n\
             \x20if (x == 5 && flag) { n = 3; }\n\
             \x20return n;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let guards: Vec<Expr> = g.branches.iter().map(|b| b.guard.clone()).collect();
        let is_flag = |e: &Expr| matches!(e, Expr::Var(v) if v == "flag");
        assert!(guards.iter().any(&is_flag));
        // `!flag` records a Unary-Not guard.
        assert!(guards
            .iter()
            .any(|e| { matches!(e, Expr::Unary { op: UnOp::Not, .. }) }));

        let dead = branch_pruning(g);
        assert!(!dead.is_empty());
        assert!(dead.iter().all(|d| {
            is_flag(&d.guard)
                || matches!(&d.guard, Expr::Unary { op: UnOp::Not, expr } if matches!(**expr, Expr::Unary { op: UnOp::Not, .. }))
        }));
    }

    /// `&&`/`||`/`?:` conditions lower each operand to its own
    /// guarded leaf edges rather than a whole-condition guard.
    #[test]
    fn logical_conditions_guard_their_leaf_edges() {
        use strata_core::dataflow::branch_pruning;
        let f = parse_str(
            "int f(int x, int y, int z) {\n\
             \x20int n = 0;\n\
             \x20if (x == 1 && y == 2) { n = 1; }\n\
             \x20if (x == 1 || y == 2) { n = 2; }\n\
             \x20if (x == 1 ? y : z) { n = 3; }\n\
             \x20return n;\n\
             }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        // Leaf operands `x == 1`/`y == 2`/`y` each contribute a
        // guard and its negation.
        assert!(g.branches.len() >= 6);
        // Unknown operands: nothing prunes.
        assert!(branch_pruning(g).is_empty());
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
    fn params_recorded_with_placeholders() {
        let f = parse_str("int f(int, int b, int (*cb)(int)) { return b; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.params, vec!["<param0>", "b", "cb"]);
        assert_eq!(g.qualifier, None);
    }

    #[test]
    fn calls_and_returns_recorded() {
        let f = parse_str(
            "int g(int a, int b) { return a + b; }\n\
             int f(int x) { int y = g(1, x); return y + 1; }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].callee, "g");
        assert!(!calls[0].method);
        assert_eq!(calls[0].args.len(), 2);
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Const(ConstValue::Int(1)))
        ));
        assert!(matches!(
            calls[0].args[1],
            Some(Expr::Var(ref v)) if v == "x"
        ));

        let rets = all_returns(g);
        assert_eq!(rets.len(), 1);
        assert!(!rets[0].unit);
        assert!(matches!(rets[0].expr, Some(Expr::Binary { .. })));
    }

    #[test]
    fn field_call_records_receiver() {
        let f = parse_str(
            "struct S { int m(int a); };\n\
             int f(struct S *s) { return s->m(1); }\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let calls = all_calls(g);
        assert_eq!(calls.len(), 1);
        assert!(calls[0].method);
        assert_eq!(calls[0].callee, "s->m");
        assert_eq!(calls[0].args.len(), 1);
        assert!(matches!(
            calls[0].args[0],
            Some(Expr::Const(ConstValue::Int(1)))
        ));
    }

    #[test]
    fn bare_return_is_unit_exit() {
        let f = parse_str("void done(int x) { return; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "done");
        let rets = all_returns(g);
        assert_eq!(rets.len(), 1);
        assert!(rets[0].unit);
        assert!(rets[0].expr.is_none());
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("int f(int x) { return x; }\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.function_id.as_deref(), Some("function:t.c::f"));
    }

    /// `int x;` binds without assigning: the declaration def is
    /// marked `uninitialized`, so a read before any assignment is a
    /// definite uninitialized use while `int x = 1` stays clean.
    #[test]
    fn bare_declaration_is_uninitialized_def() {
        use strata_core::dataflow::uninitialized_uses;

        let f = parse_str(
            "int f(int flag) {\n    int x;\n    if (flag) { x = 1; }\n    return x;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = uninitialized_uses(g);
        assert_eq!(results.len(), 1, "results: {results:?}");
        assert_eq!(results[0].variable, "x");
        assert!(!results[0].definite);

        // The declaration def itself carries the marker.
        let decl_def = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .find(|d| d.variable == "x" && d.pos.row == 1)
            .expect("declaration def for x");
        assert!(decl_def.uninitialized);

        let f2 = parse_str("int g(void) { int y = 1; return y; }\n");
        let graphs2 = function_graphs(&f2);
        let g2 = graph_for(&graphs2, "g");
        assert!(uninitialized_uses(g2).is_empty());
        let init_def = g2
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .find(|d| d.variable == "y")
            .expect("def for y");
        assert!(!init_def.uninitialized);
    }

    #[test]
    fn for_clause_records_induction_bounds() {
        let f = parse_str(
            "int f(int n) {\n\tint s = 0;\n\tfor (int i = 0; i < n; i++) {\n\t\ts += i;\n\t}\n\treturn s;\n}\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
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
    fn for_clause_step_and_bound_forms() {
        // `i <= n` is inclusive; `i += k`, `i = i + k`, `++i`, and
        // assignment-expression initializers all record.
        for (src, inclusive) in [
            (
                "int f(int n) {\n\tfor (i = 0; i <= n; i += 2) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                true,
            ),
            (
                "int f(int n) {\n\tfor (i = 0; i < n; i = i + 3) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
            ),
            (
                "int f(int n) {\n\tfor (i = 0; i < n; ++i) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            assert_eq!(g.inductions[0].inclusive, inclusive, "src: {src}");
        }
    }

    #[test]
    fn for_clause_descending_records_induction_bounds() {
        // `for (i = n; i > 0; i--)` — descending toward the bound;
        // `--`, `-= k`, and `i = i - k` steps all record.
        for (src, inclusive) in [
            (
                "int f(int n) {\n\tfor (i = n; i > 0; i--) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
            ),
            (
                "int f(int n) {\n\tfor (i = n; i >= 0; i -= 2) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                true,
            ),
            (
                "int f(int n) {\n\tfor (i = n; i > 0; i = i - 1) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
            ),
            (
                "int f(int n) {\n\tfor (i = n; i > 0; --i) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert!(ind.descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
            assert!(matches!(&ind.end, Some(Expr::Const(ConstValue::Int(0)))), "src: {src}");
        }
    }

    #[test]
    fn for_clause_flipped_comparison_records_induction() {
        // `n > i` ≡ `i < n` (ascending); `0 < i` ≡ `i > 0`
        // (descending) — the variable may sit on either side.
        for (src, descending, inclusive) in [
            (
                "int f(int n) {\n\tfor (i = 0; n > i; i++) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                false,
                false,
            ),
            (
                "int f(int n) {\n\tfor (i = n; 0 <= i; i--) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
                true,
                true,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert_eq!(ind.var, "i", "src: {src}");
            assert_eq!(ind.descending, descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
        }
    }

    #[test]
    fn while_induction_records_bounds() {
        // `while (i < n) { g(i); i++; }` — ascending; `i--` under
        // `i > 0` records descending. `++`, `+= k`, `= i + k`,
        // `--`, `-= k`, `= i - k` steps all record.
        for (src, descending, inclusive) in [
            (
                "int f(int n) {\n\tint i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            (
                "int f(int n) {\n\tint i = 0;\n\twhile (i <= n) {\n\t\tg(i);\n\t\ti += 2;\n\t}\n\treturn i;\n}\n",
                false,
                true,
            ),
            (
                "int f(int n) {\n\tint i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti = i + 3;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            (
                "int f(int n) {\n\tint i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti--;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
            (
                "int f(int n) {\n\tint i = n;\n\twhile (i >= 0) {\n\t\tg(i);\n\t\ti -= 2;\n\t}\n\treturn i;\n}\n",
                true,
                true,
            ),
            (
                "int f(int n) {\n\tint i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti = i - 1;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
            // Flipped: `n > i` ≡ `i < n` (ascending).
            (
                "int f(int n) {\n\tint i = 0;\n\twhile (n > i) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
                false,
                false,
            ),
            // Flipped: `0 < i` ≡ `i > 0` (descending).
            (
                "int f(int n) {\n\tint i = n;\n\twhile (0 < i) {\n\t\tg(i);\n\t\ti--;\n\t}\n\treturn i;\n}\n",
                true,
                false,
            ),
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert_eq!(g.inductions.len(), 1, "src: {src}");
            let ind = &g.inductions[0];
            assert_eq!(ind.var, "i", "src: {src}");
            assert_eq!(ind.descending, descending, "src: {src}");
            assert_eq!(ind.inclusive, inclusive, "src: {src}");
            let r = ind.region.expect("region ids");
            for id in [r.header, r.body, r.latch, r.exit] {
                assert!(id < g.blocks.len(), "region id {id} out of range");
            }
        }
    }

    #[test]
    fn while_induction_rejects_unmodeled_shapes() {
        for src in [
            // Nonlinear step.
            "int f(int n) {\n\tint i = 1;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti *= 2;\n\t}\n\treturn i;\n}\n",
            // Descending condition with an ascending step.
            "int f(int n) {\n\tint i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
            // `i = k - i` is not a monotone step.
            "int f(int n) {\n\tint i = n;\n\twhile (i > 0) {\n\t\tg(i);\n\t\ti = 10 - i;\n\t}\n\treturn i;\n}\n",
            // A use after the update could observe the post-step
            // value.
            "int f(int n) {\n\tint i = 0;\n\twhile (i < n) {\n\t\ti++;\n\t\tg(i);\n\t}\n\treturn i;\n}\n",
            // Two updates in the region are not a single step.
            "int f(int n) {\n\tint i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti++;\n\t\ti++;\n\t}\n\treturn i;\n}\n",
            // Non-constant step.
            "int f(int n, int k) {\n\tint i = 0;\n\twhile (i < n) {\n\t\tg(i);\n\t\ti += k;\n\t}\n\treturn i;\n}\n",
            // `!=` is not a range bound.
            "int f(int n) {\n\tint i = 0;\n\twhile (i != n) {\n\t\tg(i);\n\t\ti++;\n\t}\n\treturn i;\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }

    #[test]
    fn for_clause_rejects_unmodeled_shapes() {
        for src in [
            // A descending condition with an ascending step is not
            // a coherent induction.
            "int f(int n) {\n\tfor (i = n; i > 0; i++) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // `i = k - i` is not a monotone step.
            "int f(int n) {\n\tfor (i = n; i > 0; i = 10 - i) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // `!=` condition is not a range bound.
            "int f(int n) {\n\tfor (i = 0; i != n; i++) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // Flipped comparison with a mismatched step direction.
            "int f(int n) {\n\tfor (i = n; n > i; i--) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // Non-constant step.
            "int f(int n, int k) {\n\tfor (i = 0; i < n; i += k) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // Comma update is not a single step.
            "int f(int n) {\n\tfor (i = 0; i < n; i++, j++) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
            // No update clause.
            "int f(int n) {\n\tfor (i = 0; i < n;) {\n\t\tg(i);\n\t}\n\treturn 0;\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }
}
