//! Control-flow graph extraction for Java method and constructor
//! bodies.
//!
//! Lowers each `method_declaration`, `constructor_declaration`,
//! `compact_constructor_declaration`, and `lambda_expression` into a
//! `strata_core::dataflow::FunctionGraph` for data-flow analyses such
//! as reaching definitions and dead-store detection — the Java
//! counterpart of `go::cfg` and `python::cfg`.
//!
//! # Supported subset
//!
//! - Declarations: `local_variable_declaration` (incl. multi-declarator
//!   and `var`), enhanced-`for` loop variables, `catch` parameters,
//!   try-with-resources bindings, and lambda parameters are
//!   definitions; initializer/value expressions are uses
//! - Assignments: `assignment_expression` (`=` and op-assign `+=`,
//!   `-=`, ...), `update_expression` (`++`/`--`), including assignments
//!   nested inside expressions (uses are recorded; definitions only
//!   for statement-level targets)
//! - Expressions: all expression forms contribute their `identifier`
//!   uses; field names (`a.b`'s `b`), method names, type names,
//!   labels, pattern variables, `this`/`super`, and annotation
//!   arguments are not variable uses
//! - Control flow: `if`/`else if`/`else`, `for` (init;cond;update),
//!   enhanced `for`, `while`, `do`/`while`, `switch` (classic
//!   `case:` groups with fallthrough and arrow `case ->` rules,
//!   `yield`, `break`), `try`/`catch`/`finally`, try-with-resources,
//!   `synchronized`, `assert`, `return`/`throw`, `break`/`continue`
//!   (including labeled jumps), and labeled statements
//! - Branch guards: `if`/`for`/`while`/`do`/`switch` conditions and
//!   ternary branches that [`rhs_value`] summarizes record
//!   [`BranchGuard`]s on their outgoing edges (negated on the false
//!   edge) for the `branch-pruning` analysis
//! - Method/constructor formal parameters (incl. `...` spread and
//!   receiver parameters, which bind nothing) are entry-block
//!   definitions
//! - `lambda_expression` bodies lower to their own `FunctionGraph`s
//!   (named `<lambda@LINE:COL>`); captured variables appear as uses
//!   with no matching definition in that graph and also count as
//!   uses of the enclosing function
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - `try`/`catch`/`finally` is approximated: every block created
//!   inside the try body (plus the try entry block) can reach each
//!   catch handler; `finally` runs on normal and catch-completion
//!   paths. `return`/`break`/`continue`/`throw` inside `try` exit
//!   directly to their targets — they do not route through `finally`,
//!   and exceptions raised inside `catch`/`finally` bodies are not
//!   modeled
//! - `switch` pattern matching (`case String s`, `when` guards) is
//!   approximated: label expressions and guards contribute uses, but
//!   pattern variables are not bound and null/default selection is
//!   not modeled; classic groups fall through unless they end in an
//!   exiting statement, arrow rules never fall through
//! - `yield` is modeled as an exit to the innermost enclosing switch
//!   join; `yield` outside a switch falls back to a plain use
//! - Type expressions (declaration types, casts, `instanceof` right
//!   sides, generics, `throws`, `new` type paths) are not modeled as
//!   uses
//! - Field and array-element writes (`a.b = x`, `a[i] = x`) record
//!   uses of the receiver/index but no definition — variable
//!   identity is by name only, so member writes cannot be tracked
//! - `static_initializer` blocks, field initializers, instance
//!   initializer blocks, and annotation default values are not
//!   modeled as graphs (lambda bodies inside them still lower to
//!   their own graphs)
//! - Method references (`x::y`) record uses of the receiver
//!   expression only; the referenced member is not resolved
//! - Variable identity is by name only (see `core::dataflow`)

use std::collections::{BTreeSet, HashSet};

use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, swap_cmp, BasicBlock, BinOp, BranchGuard,
    CallRecord, ConstValue, DefId, DefValue, Definition, ErrorEdge, Expr, ExprUse, FunctionGraph,
    LoopInduction, LoopRegion, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
};
use strata_core::variant::Variant;
use tree_sitter::Node;

use super::{is_type_decl, node_text, type_decl_name, JavaFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const JAVA_CFG_ASSUMPTIONS: &[&str] = &[
    "try/catch/finally is approximated: every try-body block can reach each catch handler (recorded as error_edges for error-path analysis); finally runs on normal and catch-completion paths; return/break/continue/throw inside try exit directly without running finally; exceptions inside catch/finally are not modeled",
    "switch pattern matching is approximated: label expressions and guards contribute uses but pattern variables are not bound; classic case groups fall through unless they end in an exiting statement, arrow rules never fall through; yield exits to the innermost switch join",
    "type expressions are not modeled as uses",
    "field and array-element writes record receiver/index uses but no definition; variable identity is by name only",
    "static/instance initializer blocks, field initializers, and annotation defaults are not modeled as graphs; lambda bodies inside them lower to their own graphs",
    "method references record receiver uses only; the referenced member is not resolved",
];

/// Extract a CFG for every method, constructor, and lambda in the
/// file, in source order. The graph `name` is the bare declared name
/// (`<lambda@LINE:COL>` for lambdas).
pub fn function_graphs(file: &JavaFile) -> Vec<FunctionGraph> {
    let mut graphs = Vec::new();
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        if is_graph_root(node.kind()) {
            graphs.push(build_function(&file.source, node));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            stack.push(child);
        }
    }
    graphs.reverse();
    for graph in graphs.iter_mut() {
        prune_unreachable_edges(graph);
        graph.assign_function_id(file.path());
    }
    graphs
}

/// [`function_graphs`] paired with the file-level [`Variant`]. Java
/// has no per-declaration build gates, so every graph shares the
/// agnostic variant.
pub fn function_graphs_with_variants(file: &JavaFile) -> Vec<(FunctionGraph, Variant)> {
    function_graphs(file)
        .into_iter()
        .map(|graph| (graph, Variant::agnostic()))
        .collect()
}

/// Node kinds that lower to their own [`FunctionGraph`].
fn is_graph_root(kind: &str) -> bool {
    matches!(
        kind,
        "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "lambda_expression"
    )
}

fn pos_of(node: &Node) -> SourcePos {
    let p = node.start_position();
    SourcePos {
        row: p.row,
        col: p.column,
    }
}

fn build_function(source: &str, func: Node) -> FunctionGraph {
    // `lambda_expression` has no `name` field; name it by position so
    // multiple lambdas in one file stay distinguishable.
    let name = func
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| {
            let p = func.start_position();
            format!("<lambda@{}:{}>", p.row + 1, p.column + 1)
        });

    let mut b = CfgBuilder::new(source);
    let entry = b.new_block();
    b.current = Some(entry);

    // Formal parameters are entry definitions; type expressions are
    // not modeled as uses. Lambdas may use `identifier` /
    // `inferred_parameters` parameter forms. Parameter names feed
    // interprocedural summaries (roadmap 2D/D4).
    let mut params = Vec::new();
    if let Some(param_list) = func.child_by_field_name("parameters") {
        params = b.param_defs(param_list);
    }

    // Method bodies are `block`; constructor bodies are
    // `constructor_body` (explicit `this(...)`/`super(...)` plus
    // statements); compact constructors and lambdas use `block` or a
    // bare `expression` body.
    match func.kind() {
        "lambda_expression" => {
            if let Some(body) = func.child_by_field_name("body") {
                match body.kind() {
                    "block" => b.gen_seq(body),
                    _ => {
                        // Expression-bodied lambda: the body is an
                        // implicit return value for summaries.
                        b.gen_expression(body);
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
        }
        _ => {
            if let Some(body) = func.child_by_field_name("body") {
                b.gen_node(body);
            }
        }
    }

    // Entity-ish qualifier for interprocedural summaries: the
    // `::`-joined enclosing type names plus this function's name,
    // matching the `container::name` entity ids used by
    // `FunctionCalls`. Lambdas have no call-graph entity and get
    // `None`.
    let qualifier = if func.kind() == "lambda_expression" {
        None
    } else {
        scope_qualifier(func, source).map(|c| format!("{c}::{name}"))
    };
    FunctionGraph {
        name,
        entry,
        blocks: b.blocks,
        params,
        qualifier,
        deferred: func.kind() == "lambda_expression",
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

/// Break/continue targets implied by an enclosing labeled statement
/// (`L: for ...`, `L: while ...`, `L: do ...`, `L: switch ...`,
/// `L: <any statement>`).
struct LabelTargets {
    /// Block reached by `break L` (the construct's exit/join).
    break_target: usize,
    /// Block reached by `continue L`; `None` for `switch` and
    /// non-loop statements, which cannot be continued.
    continue_target: Option<usize>,
}

struct CfgBuilder<'a> {
    source: &'a str,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`break`/`continue`/`throw`/`yield`).
    current: Option<usize>,
    next_def: usize,
    break_stack: Vec<BreakCtx>,
    loop_stack: Vec<LoopCtx>,
    /// Label name → break/continue targets of the enclosing labeled
    /// statement. Entries live only while that statement's body is
    /// being generated.
    label_targets: std::collections::HashMap<String, LabelTargets>,
    /// Label of the labeled statement currently being generated, when
    /// its inner statement is a breakable construct; consumed by the
    /// inner generator to register [`Self::label_targets`].
    pending_label: Option<String>,
    /// Join blocks of enclosing `switch` expressions, innermost
    /// last — `yield` exits to the innermost one.
    switch_stack: Vec<usize>,
    /// Conditional edges annotated with their guard expressions
    /// (roadmap 2.2 branch guards), consumed by `branch-pruning`.
    branches: Vec<BranchGuard>,
    /// Exception-flow edges (capability X9): try-body → catch/finally
    /// edges recorded by [`Self::gen_try`].
    error_edges: Vec<ErrorEdge>,
    /// Blocks where an uncaught `throw` kills the path (X9
    /// propagation exits) — see `docs/decisions/uncaught-propagation-exits.md`.
    propagation_exits: BTreeSet<usize>,
    /// Call records gathered while computing a statement's uses,
    /// drained into [`Statement::calls`] by [`Self::emit`].
    pending_calls: Vec<CallRecord>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (capability X10): `for (init; var <cmp> end; step)` clauses
    /// with a single positive step.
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
            label_targets: std::collections::HashMap::new(),
            pending_label: None,
            switch_stack: Vec::new(),
            branches: Vec::new(),
            error_edges: Vec::new(),
            propagation_exits: BTreeSet::new(),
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

    /// Summarize a condition expression into a guard [`Expr`] for
    /// branch pruning; `None` when [`rhs_value`] cannot express it.
    fn guard_expr(&self, cond: Node) -> Option<Expr> {
        rhs_value(cond, self.source).map(def_to_expr)
    }

    /// Emit the two guarded edges of a condition decision: `from ->
    /// tt` guarded by `cond`, `from -> ft` by its negation. Falls
    /// back to plain edges when the condition cannot be summarized.
    fn cond_edges(&mut self, from: usize, cond: Option<Node>, tt: usize, ft: usize) {
        match cond.and_then(|n| self.guard_expr(n)) {
            Some(g) => {
                self.edge_guarded(from, tt, &g);
                let neg = Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(g),
                };
                self.edge_guarded(from, ft, &neg);
            }
            None => {
                self.edge(from, tt);
                self.edge(from, ft);
            }
        }
    }

    /// Record the exit/continue targets of a labeled statement so
    /// `break L`/`continue L` inside it resolve to this construct
    /// rather than the innermost one. Called by the loop/switch
    /// generators once their target blocks exist; a no-op unless
    /// [`Self::pending_label`] is set.
    fn register_label_targets(&mut self, break_target: usize, continue_target: Option<usize>) {
        if let Some(name) = self.pending_label.take() {
            self.label_targets.insert(
                name,
                LabelTargets {
                    break_target,
                    continue_target,
                },
            );
        }
    }

    /// Process all named children of a block-like node in order.
    /// Dead fallthrough does not stop the scan: `return`/`break` kill
    /// the path, but a later sibling statement still lowers into an
    /// unreachable orphan block so `unreachable-blocks` sees
    /// post-terminator dead code.
    fn gen_seq(&mut self, container: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let mut cursor = container.walk();
        for child in container.named_children(&mut cursor) {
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
            "block" | "constructor_body" | "enum_body_declarations" => self.gen_seq(node),
            "local_variable_declaration" | "field_declaration" | "constant_declaration" => {
                self.gen_local_var(node)
            }
            "expression_statement" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.gen_expression(child);
                }
            }
            "return_statement" => self.gen_return(node),
            "throw_statement" => {
                self.emit_uses(node);
                if let Some(b) = self.current {
                    self.propagation_exits.insert(b);
                }
                self.current = None;
            }
            "yield_statement" => self.gen_yield(node),
            "if_statement" => self.gen_if(node),
            "for_statement" => self.gen_for(node),
            "enhanced_for_statement" => self.gen_enhanced_for(node),
            "while_statement" => self.gen_while(node),
            "do_statement" => self.gen_do(node),
            "switch_expression" => self.gen_switch(node),
            "try_statement" | "try_with_resources_statement" => self.gen_try(node),
            "synchronized_statement" => self.gen_synchronized(node),
            "assert_statement" => self.emit_uses(node),
            "labeled_statement" => self.gen_labeled(node),
            "break_statement" | "continue_statement" => self.gen_jump(node),
            "explicit_constructor_invocation" => self.emit_uses(node),
            // `;`, local type declarations (`class`/`interface`/`enum`/
            // `record`/`@interface` inside a body), and `declaration`
            // wrappers have no data-flow effect; member function-likes
            // inside local classes still get their own graphs from the
            // top-level scan.
            ";"
            | "declaration"
            | "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
            | "import_declaration"
            | "package_declaration"
            | "module_declaration" => {}
            _ => self.emit_uses(node),
        }
    }

    /// Generate an expression appearing in statement position:
    /// assignments record definitions, `++`/`--` read+write their
    /// operand, everything else contributes uses.
    fn gen_expression(&mut self, node: Node) {
        match node.kind() {
            "assignment_expression" => self.gen_assign(node),
            "update_expression" => self.gen_update(node),
            "lambda_expression" => self.emit(lambda_capture_statement(node, self.source)),
            "local_variable_declaration" | "field_declaration" | "constant_declaration" => {
                self.gen_local_var(node)
            }
            _ => self.emit_uses(node),
        }
    }

    /// Emit uses (+ defs for assignment/update targets handled
    /// elsewhere) of an expression-ish node into the current block.
    fn emit_uses(&mut self, node: Node) {
        let uses = self.node_uses(node);
        let expr_uses = self.expr_uses_of(node);
        if uses.is_empty() && expr_uses.is_empty() && self.pending_calls.is_empty() {
            return;
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs: vec![],

            ..Default::default()
        });
    }

    /// `return [expr]` — the operand's uses/calls and a
    /// [`ReturnValue`] marker for interprocedural summaries (a bare
    /// `return` is a unit exit, a present operand summarizes or stays
    /// an unsummarized value exit). The path dies after.
    fn gen_return(&mut self, node: Node) {
        let operand = return_operand(node);
        let uses = operand
            .map(|o| {
                let mut out = Vec::new();
                collect_uses(o, self.source, &mut out);
                out
            })
            .unwrap_or_default();
        let expr_uses = operand
            .map(|o| {
                let mut out = Vec::new();
                collect_expr_uses(o, self.source, &mut out);
                out
            })
            .unwrap_or_default();
        self.collect_calls(node);
        let rv = ReturnValue {
            expr: operand.and_then(|o| expr_summary(o, self.source)),
            unit: operand.is_none(),
            pos: pos_of(&node),
        };
        self.emit(Statement {
            uses,
            expr_uses,
            returns: vec![rv],
            ..Default::default()
        });
        self.current = None;
    }

    /// `x = e`, `x op= e`, `a.b = e`, `a[i] = e` — and assignments
    /// nested inside larger expressions via [`Self::gen_expression`].
    /// `reads_target` is true only for op-assign (`+=` etc.), where
    /// the target is read before being written.
    fn gen_assign(&mut self, node: Node) {
        let reads_target = node
            .child_by_field_name("operator")
            .is_some_and(|op| node_text(&op, self.source) != "=");

        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();

        if let Some(right) = node.child_by_field_name("right") {
            uses.extend(self.node_uses(right));
            expr_uses.extend(self.expr_uses_of(right));
        }
        if let Some(left) = node.child_by_field_name("left") {
            let (u, d) = self.assign_target_parts(left, reads_target);
            uses.extend(u);
            expr_uses.extend(self.expr_uses_of(left));
            defs.extend(d);
        }
        // `x = <literal|ident|expr>`: record the summarized RHS for
        // constant propagation — a single identifier target with a
        // plain `=`. Compound assigns (`x += e`) record the
        // spelled-out `x <op> e` value for arithmetic ops so they
        // feed constant propagation and satisfy induction update
        // shapes.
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
                        defs[0].rhs_is_call = is_bare_call(r);
                        if let Some(value) = rhs_value(r, self.source) {
                            defs[0].value = Some(value);
                        }
                    }
                }
            }
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// Uses and definitions for one assignment target. Identifiers
    /// are definitions (`=`) or use+definition (op-assign); other
    /// target shapes (`field_access`, `array_access`) evaluate as
    /// uses of their receiver/index — member writes are not
    /// definitions (name-only variable identity).
    fn assign_target_parts(
        &mut self,
        node: Node,
        reads_target: bool,
    ) -> (Vec<VariableUse>, Vec<Definition>) {
        match node.kind() {
            "identifier" => {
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
            }
            "underscore_pattern" => (Vec::new(), Vec::new()),
            _ => (self.node_uses(node), Vec::new()),
        }
    }

    /// `i++` / `i--`: the operand is read and written when it is a
    /// plain identifier; other operand shapes contribute uses only.
    /// Identifier targets record the spelled-out `x + 1`/`x - 1`
    /// value so updates feed constant propagation and induction
    /// update shapes.
    fn gen_update(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "identifier" {
                let name = node_text(&child, self.source).to_string();
                let pos = pos_of(&child);
                uses.push(VariableUse {
                    variable: name.clone(),
                    pos,
                });
                defs.push(self.def(&name, pos));
            } else {
                uses.extend(self.node_uses(child));
                expr_uses.extend(self.expr_uses_of(child));
            }
        }
        // `update_expression` has no operator field — the `++`/`--`
        // token is anonymous; distinguish via the node text.
        if defs.len() == 1 {
            let text = node_text(&node, self.source);
            let bop = if text.contains("++") {
                Some(BinOp::Add)
            } else if text.contains("--") {
                Some(BinOp::Sub)
            } else {
                None
            };
            if let Some(bop) = bop {
                defs[0].value = Some(DefValue::Expr(Expr::Binary {
                    op: bop,
                    lhs: Box::new(Expr::Var(defs[0].variable.clone())),
                    rhs: Box::new(Expr::Const(ConstValue::Int(1))),
                }));
            }
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// `if (cond) stmt [else stmt | else if ...]`.
    fn gen_if(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if self.current.is_none() {
            return;
        }

        let cond = node.child_by_field_name("condition").map(unwrap_parens);
        if let Some(cond) = cond {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let then_b = self.new_block();

        let alternative = node.child_by_field_name("alternative");
        let else_b = alternative.map(|_| self.new_block());
        let false_target = else_b.unwrap_or(join);
        self.cond_edges(c, cond, then_b, false_target);

        self.current = Some(then_b);
        if let Some(cons) = node.child_by_field_name("consequence") {
            self.gen_node(cons);
        }
        if let Some(t) = self.current.take() {
            self.edge(t, join);
        }

        if let (Some(eb), Some(alt)) = (else_b, alternative) {
            self.current = Some(eb);
            if alt.kind() == "if_statement" {
                // `else if`: nested if sharing this join via an edge
                // from its own join block.
                self.gen_if(alt);
            } else {
                self.gen_node(alt);
            }
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
    }

    /// `for (init; cond; update) stmt`.
    fn gen_for(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        if let Some(init) = node.child_by_field_name("init") {
            self.current = Some(c);
            self.gen_expression(init);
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
        self.register_label_targets(done, Some(continue_target));

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        if let Some(cond) = node.child_by_field_name("condition") {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
            self.cond_edges(cond_b, Some(cond), body_b, done);
        } else {
            // Infinite loop: only `break` reaches `done`.
            self.edge(cond_b, body_b);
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
    /// Java clause shape (`for (int i = 0; i < n; i++)`,
    /// `for (i = 0; i <= n; i += k)`, `for (int i = n; i > 0; i--)`).
    /// Only `<`/`<=`/`>`/`>=` conditions with the variable on the
    /// left and a single constant step toward `end` record; every
    /// other shape stays unmodeled.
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
        // directed toward `end`.
        let update = node.child_by_field_name("update")?;
        if !self.is_step(update, &var, descending) {
            return None;
        }

        // `start` is best-effort from the initializer (`T i = e`
        // declaration or `i = e`); anything else leaves it open.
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
    /// initializer binds it (`T i = e` or `i = e`). Anything else —
    /// no initializer, a different target, multiple declarators —
    /// yields `None`.
    fn for_init_start(&self, node: Node, var: &str) -> Option<Expr> {
        let init = node.child_by_field_name("init")?;
        let (target, value) = match init.kind() {
            "local_variable_declaration" => {
                let mut cursor = init.walk();
                let mut declarators = init
                    .children_by_field_name("declarator", &mut cursor)
                    .filter(|d| d.kind() == "variable_declarator");
                let d = declarators.next()?;
                if declarators.next().is_some() {
                    return None;
                }
                (
                    d.child_by_field_name("name")?,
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

    /// Whether `update` is a single constant step on `var` directed
    /// toward the loop bound: `var++`/`++var`, `var += k`, or
    /// `var = var + k` / `var = k + var` ascending; `var--`/`--var`,
    /// `var -= k`, or `var = var - k` descending (`var = k - var` is
    /// not monotone and never matches).
    fn is_step(&self, update: Node, var: &str, descending: bool) -> bool {
        let is_var = |n: Node| n.kind() == "identifier" && node_text(&n, self.source) == var;
        let pos_const = |e: &Expr| matches!(e, Expr::Const(ConstValue::Int(k)) if *k > 0);
        match update.kind() {
            "update_expression" => {
                // `update_expression` has no operator field — the
                // `++`/`--` token is anonymous; the named child is
                // the operand.
                let text = node_text(&update, self.source);
                let want = if descending { "--" } else { "++" };
                text.contains(want)
                    && update
                        .named_children(&mut update.walk())
                        .next()
                        .is_some_and(is_var)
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
                let want_op = if descending { BinOp::Sub } else { BinOp::Add };
                match node_text(&op, self.source) {
                    op_text if op_text == compound => {
                        expr_summary(right, self.source).is_some_and(|e| pos_const(&e))
                    }
                    "=" => match expr_summary(right, self.source) {
                        Some(Expr::Binary { op, lhs, rhs }) if op == want_op => {
                            if descending {
                                // `i = i - k` only — `i = k - i` is
                                // not a monotone step.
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

    /// `for (T x : expr) stmt` — the collection expression is
    /// evaluated once; the loop variable re-binds each iteration.
    fn gen_enhanced_for(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let eval_b = self.new_block();
        let loop_b = self.new_block();
        let body_b = self.new_block();
        let done = self.new_block();

        self.edge(c, eval_b);
        self.current = Some(eval_b);
        if let Some(value) = node.child_by_field_name("value") {
            self.emit_uses(value);
        }
        self.edge(eval_b, loop_b);
        self.edge(loop_b, body_b);
        self.edge(loop_b, done); // collection may be empty

        self.current = Some(body_b);
        if let Some(name) = node.child_by_field_name("name") {
            if name.kind() == "identifier" {
                let text = node_text(&name, self.source).to_string();
                let d = self.def(&text, pos_of(&name));
                self.emit(Statement {
                    uses: vec![],
                    defs: vec![d],
                    ..Default::default()
                });
            }
        }
        self.register_label_targets(done, Some(loop_b));
        self.break_stack.push(BreakCtx { target: done });
        self.loop_stack.push(LoopCtx {
            continue_target: loop_b,
        });
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_node(body);
        }
        self.break_stack.pop();
        self.loop_stack.pop();
        if let Some(t) = self.current.take() {
            self.edge(t, loop_b);
        }
        self.current = Some(done);
    }

    /// `while (cond) stmt`.
    fn gen_while(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let cond_b = self.new_block();
        let body_b = self.new_block();
        self.register_label_targets(done, Some(cond_b));

        self.edge(c, cond_b);
        self.current = Some(cond_b);
        let cond = node.child_by_field_name("condition").map(unwrap_parens);
        if let Some(cond) = cond {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }
        self.cond_edges(cond_b, cond, body_b, done);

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
        if let Some(cond) = cond {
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
        let guard = self.guard_expr(cond)?;
        let Expr::Binary { op, lhs, rhs } = &guard else {
            return None;
        };
        // `var <cmp> end` with the variable on either side — `end >
        // var` normalizes to `var < end` via `swap_cmp`. When both
        // sides are variables, try the left binding first, then the
        // right (`n > i` updates `i`, not `n`).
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

    /// `do stmt while (cond)` — the body runs before the condition.
    fn gen_do(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let Some(c) = self.current else { return };

        let done = self.new_block();
        let cond_b = self.new_block();
        self.register_label_targets(done, Some(cond_b));

        // Body entry is a fresh block so the back edge lands cleanly.
        let body_b = self.new_block();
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
        let cond = node.child_by_field_name("condition").map(unwrap_parens);
        if let Some(cond) = cond {
            let uses = self.node_uses(cond);
            let expr_uses = self.expr_uses_of(cond);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }
        self.cond_edges(cond_b, cond, body_b, done);
        self.current = Some(done);
    }

    /// `switch (cond) { ... }` — covers both switch statements and
    /// switch expressions (the grammar uses `switch_expression` for
    /// both). Classic `case:` groups fall through unless they end in
    /// an exiting statement; arrow `case ->` rules never fall
    /// through. `yield` exits to the join; `break` targets the join.
    fn gen_switch(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let join = self.new_block();
        let head = self.new_block();
        self.edge(c, head);
        self.current = Some(head);

        if let Some(cond) = node.child_by_field_name("condition").map(unwrap_parens) {
            self.emit_uses(cond);
        }

        // Case-label and guard expressions are evaluated while
        // matching; collect them up front so their uses land in the
        // head block (constants and guards — an approximation of
        // Java's ordered matching).
        let mut label_exprs = Vec::new();
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for child in body.named_children(&mut cursor) {
                collect_switch_label_exprs(child, &mut label_exprs);
            }
        }
        for expr in label_exprs {
            let uses = self.node_uses(expr);
            let expr_uses = self.expr_uses_of(expr);
            if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses,
                    defs: vec![],

                    ..Default::default()
                });
            }
        }

        self.register_label_targets(join, None);
        self.break_stack.push(BreakCtx { target: join });
        self.switch_stack.push(join);

        let mut fallthrough_exit: Option<usize> = None;
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for clause in body.named_children(&mut cursor) {
                match clause.kind() {
                    "switch_block_statement_group" => {
                        let cb = self.new_block();
                        self.edge(head, cb);
                        if let Some(prev) = fallthrough_exit.take() {
                            self.edge(prev, cb);
                        }
                        self.current = Some(cb);
                        self.gen_switch_group(clause);
                        // Classic groups fall through when their path
                        // is still live after the last statement.
                        if let Some(t) = self.current.take() {
                            fallthrough_exit = Some(t);
                        }
                    }
                    "switch_rule" => {
                        let cb = self.new_block();
                        self.edge(head, cb);
                        if let Some(prev) = fallthrough_exit.take() {
                            // A fallthrough exit cannot reach an arrow
                            // rule in valid Java; keep the edge for
                            // error-tolerant parses.
                            self.edge(prev, cb);
                        }
                        self.current = Some(cb);
                        self.gen_switch_rule(clause);
                        if let Some(t) = self.current.take() {
                            self.edge(t, join);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.switch_stack.pop();
        self.break_stack.pop();
        if let Some(t) = fallthrough_exit.take() {
            self.edge(t, join);
        }
        self.edge(head, join); // no case matched
        self.current = Some(join);
    }

    /// Generate the statement list of a classic `case:` group
    /// (`switch_block_statement_group`): `switch_label` children are
    /// skipped (their expressions were emitted in the head block);
    /// remaining children are statements.
    fn gen_switch_group(&mut self, group: Node) {
        let mut cursor = group.walk();
        for child in group.named_children(&mut cursor) {
            match child.kind() {
                "switch_label" => {}
                _ => self.gen_node(child),
            }
        }
    }

    /// Generate an arrow `case ->` rule (`switch_rule`): the body is a
    /// `block`, an `expression_statement`, or a `throw_statement`.
    fn gen_switch_rule(&mut self, rule: Node) {
        let mut cursor = rule.walk();
        for child in rule.named_children(&mut cursor) {
            match child.kind() {
                "switch_label" => {}
                _ => self.gen_node(child),
            }
        }
    }

    /// `try [ (resources) ] { body } [catch (...) { }] [finally { }]`.
    ///
    /// Approximation (see module docs): every block created while
    /// lowering the try body — plus the entry block — can reach each
    /// catch handler; the try's normal exit, every catch exit, and
    /// (for `finally`) every try-body block reach the finally entry.
    /// Abnormal exits inside the try (`return`/`break`/`continue`/
    /// `throw`) bypass `finally` entirely.
    fn gen_try(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        // Try-with-resources bindings are evaluated once up front.
        if let Some(resources) = node.child_by_field_name("resources") {
            self.gen_resources(resources);
            if self.current.is_none() {
                return;
            }
        }
        let c = self.current.unwrap_or(c);

        let join = self.new_block();
        let body_start = self.blocks.len();

        if let Some(body) = node.child_by_field_name("body") {
            self.gen_seq(body);
        }
        let normal_exit = self.current.take();

        // Blocks that may throw: everything created during the try
        // body plus the entry block (which may hold pre-try
        // statements — an over-approximation).
        let mut try_blocks: Vec<usize> = (body_start..self.blocks.len()).collect();
        try_blocks.push(c);

        let catch_clauses: Vec<Node> = {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .filter(|ch| ch.kind() == "catch_clause")
                .collect()
        };
        let finally_clause = {
            let mut cursor = node.walk();
            let found = node
                .named_children(&mut cursor)
                .find(|ch| ch.kind() == "finally_clause");
            found
        };

        if let Some(fin) = &finally_clause {
            let fin_b = self.new_block();
            // Exceptions on any try-body path reach `finally` (which
            // then continues — catch bodies' own exceptions are not
            // modeled). These are error-flow edges (X9).
            for &tb in &try_blocks {
                self.edge_error(tb, fin_b);
            }
            if catch_clauses.is_empty() {
                // try-finally: exceptions propagate through finally
                // to the join (approximation).
            }
            for clause in &catch_clauses {
                let cb = self.new_block();
                for &tb in &try_blocks {
                    self.edge_error(tb, cb);
                }
                self.current = Some(cb);
                self.gen_catch(*clause);
                if let Some(t) = self.current.take() {
                    self.edge(t, fin_b);
                }
            }
            if let Some(t) = normal_exit {
                self.edge(t, fin_b);
            }
            self.current = Some(fin_b);
            if let Some(block) = fin.named_children(&mut fin.walk()).next() {
                if block.kind() == "block" {
                    self.gen_seq(block);
                }
            }
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
            self.current = Some(join);
            return;
        }

        // No finally: catch exits and the normal exit go to the join.
        for clause in &catch_clauses {
            let cb = self.new_block();
            for &tb in &try_blocks {
                self.edge_error(tb, cb);
            }
            self.current = Some(cb);
            self.gen_catch(*clause);
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        if let Some(t) = normal_exit {
            self.edge(t, join);
        }
        self.current = Some(join);
    }

    /// Generate one `catch (...) { body }`: the exception parameter is
    /// a definition in the handler block.
    fn gen_catch(&mut self, clause: Node) {
        if let Some(param) = clause
            .named_children(&mut clause.walk())
            .find(|c| c.kind() == "catch_formal_parameter")
        {
            if let Some(name) = param.child_by_field_name("name") {
                if name.kind() == "identifier" {
                    let text = node_text(&name, self.source).to_string();
                    let d = self.def(&text, pos_of(&name));
                    self.emit(Statement {
                        uses: vec![],
                        defs: vec![d],
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(body) = clause.child_by_field_name("body") {
            self.gen_seq(body);
        }
    }

    /// Generate a `resource_specification`: each `resource` either
    /// binds `name = value` (definition + uses) or references an
    /// existing variable/field (uses only, Java 9+ form).
    fn gen_resources(&mut self, spec: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();
        let mut cursor = spec.walk();
        for res in spec.named_children(&mut cursor) {
            if res.kind() != "resource" {
                continue;
            }
            if let Some(value) = res.child_by_field_name("value") {
                uses.extend(self.node_uses(value));
                expr_uses.extend(self.expr_uses_of(value));
                if let Some(name) = res.child_by_field_name("name") {
                    if name.kind() == "identifier" {
                        let text = node_text(&name, self.source).to_string();
                        let mut d = self.def(&text, pos_of(&name));
                        d.rhs_is_call = is_bare_call(value);
                        if let Some(v) = rhs_value(value, self.source) {
                            d.value = Some(v);
                        }
                        defs.push(d);
                    }
                }
            } else {
                // Effectively-final resource: `try (existing)`.
                uses.extend(self.node_uses(res));
                expr_uses.extend(self.expr_uses_of(res));
            }
        }
        if !uses.is_empty()
            || !expr_uses.is_empty()
            || !defs.is_empty()
            || !self.pending_calls.is_empty()
        {
            self.emit(Statement {
                uses,
                expr_uses,
                defs,
                ..Default::default()
            });
        }
    }

    /// `synchronized (expr) stmt` — the monitor expression contributes
    /// uses; the body lowers inline (no branching).
    fn gen_synchronized(&mut self, node: Node) {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "parenthesized_expression" {
                self.emit_uses(child);
            }
        }
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_seq(body);
        }
    }

    /// `yield expr` — exits the innermost enclosing switch to its join
    /// (value flow is not modeled). Outside a switch it degrades to a
    /// plain use.
    fn gen_yield(&mut self, node: Node) {
        self.emit_uses(node);
        if let Some(&join) = self.switch_stack.last() {
            if let Some(c) = self.current.take() {
                self.edge(c, join);
            }
        }
    }

    /// `L: stmt` — Java has no `goto`; labels exist only for
    /// `break L`/`continue L`. The labeled statement gets its own
    /// entry block so labeled jumps land exactly at it. Labeled
    /// breakables (`for`/`while`/`do`/`switch`) register their own
    /// break/continue targets via [`Self::pending_label`]; any other
    /// labeled statement registers a break-only target to its exit
    /// (`continue L` is invalid there and falls back to the innermost
    /// loop).
    fn gen_labeled(&mut self, node: Node) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        let label = node
            .named_children(&mut node.walk())
            .find(|c| c.kind() == "identifier")
            .map(|l| node_text(&l, self.source).to_string());
        let inner = node
            .named_children(&mut node.walk())
            .find(|c| c.kind() != "identifier");

        // Dead code: without `goto`, nothing can jump into a labeled
        // statement, so unlabeled fallthrough death stays dead.
        let Some(c) = self.current else { return };
        let lb = self.new_block();
        self.edge(c, lb);
        self.current = Some(lb);

        match inner {
            Some(i) if is_breakable_kind(i.kind()) => {
                self.pending_label = label.clone();
                self.gen_node(i);
                // The breakable's generator consumed `pending_label`
                // via `register_label_targets`; clear defensively.
                self.pending_label = None;
            }
            Some(i) => {
                let join = self.new_block();
                if let Some(name) = &label {
                    self.label_targets.insert(
                        name.clone(),
                        LabelTargets {
                            break_target: join,
                            continue_target: None,
                        },
                    );
                }
                self.gen_node(i);
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
                self.current = Some(join);
            }
            None => {}
        }
        if let Some(name) = label {
            self.label_targets.remove(&name);
        }
    }

    /// `break [label]` / `continue [label]`: edge to the target and
    /// the fallthrough path dies. A label resolves through
    /// [`Self::label_targets`] to the enclosing labeled statement's
    /// exit/continue block; unknown labels (invalid Java) fall back
    /// to the innermost breakable/loop binding.
    fn gen_jump(&mut self, node: Node) {
        if let Some(c) = self.current {
            let is_break = node.kind() == "break_statement";
            let label = node
                .named_children(&mut node.walk())
                .find(|c| c.kind() == "identifier")
                .map(|l| node_text(&l, self.source).to_string());
            let labeled = label.as_deref().and_then(|name| {
                self.label_targets.get(name).and_then(|t| {
                    if is_break {
                        Some(t.break_target)
                    } else {
                        t.continue_target
                    }
                })
            });
            let target = labeled.or_else(|| {
                if is_break {
                    self.break_stack.last().map(|b| b.target)
                } else {
                    self.loop_stack.last().map(|l| l.continue_target)
                }
            });
            if let Some(t) = target {
                self.edge(c, t);
            }
        }
        self.current = None;
    }

    /// `local_variable_declaration` / `field_declaration` /
    /// `constant_declaration` inside a body: each `variable_declarator`
    /// binds its name (a definition) and evaluates its initializer
    /// (uses). Type expressions are not modeled.
    fn gen_local_var(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();
        let mut cursor = node.walk();
        for decl in node.children_by_field_name("declarator", &mut cursor) {
            if decl.kind() != "variable_declarator" {
                continue;
            }
            if let Some(value) = decl.child_by_field_name("value") {
                uses.extend(self.node_uses(value));
                expr_uses.extend(self.expr_uses_of(value));
            }
            if let Some(name) = decl.child_by_field_name("name") {
                match name.kind() {
                    "identifier" => {
                        let text = node_text(&name, self.source).to_string();
                        let mut d = self.def(&text, pos_of(&name));
                        // `T x = <literal|ident|expr>`: record the
                        // summarized RHS for constant propagation
                        // (single-declarator declarations only).
                        if let Some(value) = decl.child_by_field_name("value") {
                            d.rhs_is_call = is_bare_call(value);
                            if let Some(v) = rhs_value(value, self.source) {
                                d.value = Some(v);
                            }
                        }
                        // `int x;` binds without assigning (Java
                        // definite-assignment rules make later reads
                        // before assignment illegal); mark the def
                        // uninitialized so analyses do not treat the
                        // declaration as an assignment.
                        d.uninitialized = decl.child_by_field_name("value").is_none();
                        defs.push(d);
                    }
                    "underscore_pattern" => {}
                    _ => {}
                }
            }
        }
        if !uses.is_empty()
            || !expr_uses.is_empty()
            || !defs.is_empty()
            || !self.pending_calls.is_empty()
        {
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
        }
    }

    /// Definitions for one `formal_parameters` node: every
    /// `formal_parameter`/`spread_parameter` `name` is a definition;
    /// `receiver_parameter` (`this`) and type expressions bind
    /// nothing. Returns the bound parameter names for
    /// interprocedural summaries; each definition carries a `Var`
    /// self-reference so a proven-constant seed survives the
    /// parameter's own entry definition.
    fn param_defs(&mut self, params: Node) -> Vec<String> {
        let mut names = Vec::new();
        let mut emit_param = |b: &mut Self, name_node: Node| {
            if name_node.kind() != "identifier" {
                return;
            }
            let text = node_text(&name_node, b.source).to_string();
            names.push(text.clone());
            let mut d = b.def(&text, pos_of(&name_node));
            d.value = Some(DefValue::Var(text));
            b.emit(Statement {
                uses: vec![],
                defs: vec![d],
                ..Default::default()
            });
        };
        match params.kind() {
            "identifier" => {
                // Single-identifier lambda parameter: `x -> ...`.
                emit_param(self, params);
                return names;
            }
            "inferred_parameters" => {
                // `(x, y) -> ...` untyped lambda parameters.
                let children: Vec<Node> = params
                    .named_children(&mut params.walk())
                    .filter(|c| c.kind() == "identifier")
                    .collect();
                for child in children {
                    emit_param(self, child);
                }
                return names;
            }
            _ => {}
        }
        let decls: Vec<Node> = params.named_children(&mut params.walk()).collect();
        for decl in decls {
            let name_node = match decl.kind() {
                "formal_parameter" => decl.child_by_field_name("name"),
                "spread_parameter" => decl
                    .named_children(&mut decl.walk())
                    .find(|c| c.kind() == "variable_declarator")
                    .and_then(|vd| vd.child_by_field_name("name")),
                _ => None,
            };
            if let Some(name) = name_node {
                emit_param(self, name);
            }
        }
        names
    }

    /// Variable uses in an expression subtree. Only `identifier`
    /// nodes in value position count: field names, method names, type
    /// names, labels, pattern variables, `this`/`super`, and members
    /// of skipped subtrees (type declarations, annotations, class
    /// bodies) are not uses; `lambda_expression` interiors are a
    /// separate scope. Call expressions encountered along the way
    /// are recorded into [`Self::pending_calls`] for
    /// [`Statement::calls`].
    fn node_uses(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, &mut out);
        self.collect_calls(node);
        out
    }

    /// Collect [`CallRecord`]s from an expression/statement subtree
    /// into [`Self::pending_calls`]. Mirrors [`collect_uses`]'s scope
    /// rules: `lambda_expression` interiors and nested function-like
    /// declarations lower to their own graphs and are not descended
    /// into.
    fn collect_calls(&mut self, node: Node) {
        collect_java_call_records(node, self.source, &mut self.pending_calls);
    }

    /// Compound expressions read inside an expression subtree — the
    /// [`ExprUse`] counterpart of [`Self::node_uses`].
    fn expr_uses_of(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        collect_expr_uses(node, self.source, &mut out);
        out
    }
}

/// Whether a statement kind is a breakable/continuable construct for
/// labeled-statement purposes (`break L` target / `continue L`
/// target).
fn is_breakable_kind(kind: &str) -> bool {
    matches!(
        kind,
        "for_statement"
            | "enhanced_for_statement"
            | "while_statement"
            | "do_statement"
            | "switch_expression"
    )
}

/// Unwrap nested `parenthesized_expression` nodes to the innermost
/// expression (conditions arrive wrapped).
/// Map a compound-assignment operator token (`+=`, `-=`, ...) to the
/// [`BinOp`] spelling of `x <op> e`; operators without an `Expr`
/// spelling (`&=`, `|=`, `^=`, `<<=`, `>>=`, `>>>=`) return `None`.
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

fn expr_has_var(expr: &Expr, var: &str) -> bool {
    match expr {
        Expr::Var(v) => v == var,
        Expr::Unary { expr, .. } => expr_has_var(expr, var),
        Expr::Binary { lhs, rhs, .. } => expr_has_var(lhs, var) || expr_has_var(rhs, var),
        _ => false,
    }
}

fn unwrap_parens(mut node: Node) -> Node {
    while node.kind() == "parenthesized_expression" {
        match node.named_children(&mut node.walk()).next() {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// Collect every `switch_label` expression/guard inside a switch
/// clause for head-block emission. Only descends through switch
/// structure nodes — case bodies' own statements (and any nested
/// switches) are not scanned.
fn collect_switch_label_exprs<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "switch_label" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                match child.kind() {
                    "guard" => out.push(child),
                    "pattern"
                    | "type_pattern"
                    | "record_pattern"
                    | "record_pattern_body"
                    | "record_pattern_component"
                    | "underscore_pattern" => collect_switch_label_exprs(child, out),
                    // Case value expressions (`case 1`, `case FOO`,
                    // `case A, B`) arrive as concrete expression
                    // nodes.
                    _ => out.push(child),
                }
            }
        }
        "switch_block" | "switch_block_statement_group" | "switch_rule" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                collect_switch_label_exprs(child, out);
            }
        }
        _ => {}
    }
}

/// Uses statement for a bare `lambda_expression` in statement
/// position: its captures count as uses of the enclosing function.
fn lambda_capture_statement(lit: Node, source: &str) -> Statement {
    Statement {
        uses: lambda_capture_uses(lit, source),
        ..Default::default()
    }
}

/// Variables a `lambda_expression` body reads from the enclosing
/// scope: uses in the literal's own graph with no reaching definition
/// inside it (parameters are local to the lambda). Mirrors the Go
/// `func_literal` capture rule.
fn lambda_capture_uses(lit: Node, source: &str) -> Vec<VariableUse> {
    let graph = build_function(source, lit);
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
    match node.kind() {
        "identifier" => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        "lambda_expression" => {
            out.extend(lambda_capture_uses(node, source));
            return;
        }
        // Field/method names, type names, package qualifiers' type
        // parts, labels, pattern variables, and annotation arguments
        // are not variable uses.
        "field_access" => {
            if let Some(object) = node.child_by_field_name("object") {
                collect_uses(object, source, out);
            }
            return;
        }
        "method_invocation" => {
            if let Some(object) = node.child_by_field_name("object") {
                collect_uses(object, source, out);
            }
            if let Some(args) = node.child_by_field_name("arguments") {
                collect_uses(args, source, out);
            }
            return;
        }
        "method_reference" => {
            // `recv::member` / `Type::member`: only the receiver
            // expression reads variables; type and member names do
            // not.
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "primary_expression" {
                    collect_uses(child, source, out);
                }
            }
            return;
        }
        "object_creation_expression" => {
            // `new T(args)`: type path and annotations are not uses;
            // arguments are. An anonymous `class_body` is a separate
            // scope — its members get their own graphs.
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                match child.kind() {
                    "argument_list" => collect_uses(child, source, out),
                    "class_body" | "annotation" | "marker_annotation" => {}
                    "type_arguments" | "dimensions" | "dimensions_expr" => {}
                    _ => {
                        // `primary_expression` qualifier in
                        // `outer.new Inner()` reads the qualifier.
                        if child.kind() == "primary_expression" {
                            collect_uses(child, source, out);
                        }
                    }
                }
            }
            return;
        }
        "array_access" => {
            if let Some(array) = node.child_by_field_name("array") {
                collect_uses(array, source, out);
            }
            if let Some(index) = node.child_by_field_name("index") {
                collect_uses(index, source, out);
            }
            return;
        }
        "cast_expression" => {
            if let Some(value) = node.child_by_field_name("value") {
                collect_uses(value, source, out);
            }
            return;
        }
        "instanceof_expression" => {
            // `x instanceof T [pattern]`: only the left side reads;
            // the type and any pattern variable bind rather than
            // read.
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() != "pattern" && !is_type_kind(child.kind()) {
                    collect_uses(child, source, out);
                }
            }
            return;
        }
        "assignment_expression" => {
            // Nested assignments contribute uses only: the RHS
            // always reads; the LHS reads for op-assign and for
            // composite targets (member writes are not defs here).
            if let Some(right) = node.child_by_field_name("right") {
                collect_uses(right, source, out);
            }
            if let Some(left) = node.child_by_field_name("left") {
                let reads = node
                    .child_by_field_name("operator")
                    .is_some_and(|op| node_text(&op, source) != "=")
                    || !matches!(left.kind(), "identifier" | "underscore_pattern");
                if reads {
                    collect_uses(left, source, out);
                }
            }
            return;
        }
        "type_identifier"
        | "scoped_identifier"
        | "scoped_type_identifier"
        | "generic_type"
        | "type_arguments"
        | "wildcard"
        | "type_parameter"
        | "type_bound"
        | "marker_annotation"
        | "annotation"
        | "annotation_argument_list"
        | "modifiers"
        | "dimensions"
        | "class_literal"
        | "package_declaration"
        | "import_declaration"
        | "module_declaration"
        | "void_type"
        | "integral_type"
        | "floating_point_type"
        | "boolean_type"
        | "array_type"
        | "annotated_type"
        | "pattern"
        | "type_pattern"
        | "record_pattern"
        | "record_pattern_body"
        | "record_pattern_component"
        | "underscore_pattern"
        | "this"
        | "super"
        | "block"
        | "constructor_body"
        | "switch_expression"
        | "try_statement"
        | "try_with_resources_statement"
        | "if_statement"
        | "for_statement"
        | "enhanced_for_statement"
        | "while_statement"
        | "do_statement"
        | "synchronized_statement"
        | "assert_statement"
        | "labeled_statement"
        | "break_statement"
        | "continue_statement"
        | "return_statement"
        | "throw_statement"
        | "yield_statement"
        | "local_variable_declaration"
        | "explicit_constructor_invocation"
        | "catch_clause"
        | "finally_clause"
        | "resource_specification"
        | "class_body"
        | "interface_body"
        | "enum_body"
        | "annotation_type_body"
        | "enum_constant"
        | "field_declaration"
        | "constant_declaration"
        | "method_declaration"
        | "constructor_declaration"
        | "compact_constructor_declaration"
        | "annotation_type_element_declaration"
        | "record_declaration"
        | "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "variable_declarator"
        | "formal_parameter"
        | "spread_parameter"
        | "receiver_parameter"
        | "catch_formal_parameter"
        | "resource"
        | "program"
        | ";" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_uses(child, source, out);
    }
}

/// Whether a node kind is a type-position node (skipped as uses).
fn is_type_kind(kind: &str) -> bool {
    matches!(
        kind,
        "type_identifier"
            | "scoped_identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "type_arguments"
            | "wildcard"
            | "array_type"
            | "annotated_type"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
    )
}

/// Collect compound-expression uses from an expression subtree.
/// Every `binary_expression`/`unary_expression` node that
/// [`rhs_value`] summarizes to a [`DefValue::Expr`] tree is recorded
/// at its own position; children are still visited so nested
/// subexpressions each get their own use. Traversal scope rules
/// mirror [`collect_uses`]: `lambda_expression` interiors are a
/// separate scope.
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
        "lambda_expression" => return,
        // Non-expression subtrees contribute no compound uses; the
        // skip list mirrors `collect_uses` for the common cases and
        // otherwise descends harmlessly (type nodes contain no
        // binary/unary expressions).
        "class_body"
        | "interface_body"
        | "enum_body"
        | "annotation_type_body"
        | "method_declaration"
        | "constructor_declaration"
        | "block" => return,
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
/// unary `-`/`!`/`+` fold where possible; everything else (calls,
/// floats, `null`, strings with interpolation) is `None`.
/// `true` when `node` is exactly one call — `f(...)`, `o.f(...)`,
/// or `new T(...)` — the `x = f()` shape. Parentheses unwrap;
/// casts (`(T) e`), `x++`, ternaries, and every other wrapper stay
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
        "method_invocation" | "object_creation_expression" => true,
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
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal" => {
            java_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i)))
        }
        "string_literal" | "character_literal" => {
            let text = node_text(&node, source);
            java_string(text).map(|s| DefValue::Const(ConstValue::Str(s)))
        }
        "true" => Some(DefValue::Const(ConstValue::Bool(true))),
        "false" => Some(DefValue::Const(ConstValue::Bool(false))),
        "null_literal" => Some(DefValue::Const(ConstValue::Null)),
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
/// node via its `left`/`operator`/`right` fields.
fn binary_parts<'s, 't>(node: Node<'t>, source: &'s str) -> Option<(&'s str, Node<'t>, Node<'t>)> {
    let left = node.child_by_field_name("left")?;
    let right = node.child_by_field_name("right")?;
    let op = node.child_by_field_name("operator")?;
    Some((node_text(&op, source), left, right))
}

/// Map an operator token to a [`BinOp`]; unsupported operators
/// (bitwise `&`/`|`/`^`, shifts, `instanceof`, ...) return `None`.
fn binop(text: &str) -> Option<BinOp> {
    Some(match text {
        "+" => BinOp::Add,
        "-" => BinOp::Sub,
        "*" => BinOp::Mul,
        "/" => BinOp::Div,
        "%" => BinOp::Rem,
        "==" => BinOp::Eq,
        "!=" => BinOp::Ne,
        "<" => BinOp::Lt,
        "<=" => BinOp::Le,
        ">" => BinOp::Gt,
        ">=" => BinOp::Ge,
        "&&" => BinOp::And,
        "||" => BinOp::Or,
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

/// `-x`/`!x`/`+x` summaries: integer-literal negation stays a
/// [`DefValue::Const`] fast path; general operands become
/// [`DefValue::Expr`] trees evaluated during constant propagation.
fn unary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    let op = node.child_by_field_name("operator")?;
    let arg = node.child_by_field_name("operand")?;
    let op_text = node_text(&op, source);
    let mut inner = arg;
    while inner.kind() == "parenthesized_expression" {
        inner = inner.named_children(&mut inner.walk()).next()?;
    }
    if inner.kind() == "decimal_integer_literal" && matches!(op_text, "-" | "+") {
        let sign: i64 = if op_text == "-" { -1 } else { 1 };
        return java_int(node_text(&inner, source))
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

/// Parse a Java integer literal as `i64`: decimal, `0x` hex, `0`
/// octal, `0b` binary, `_` separators, and an optional `L`/`l` long
/// suffix. Floats and other literals return `None`.
fn java_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    let t = t
        .strip_suffix('L')
        .or_else(|| t.strip_suffix('l'))
        .unwrap_or(&t)
        .to_string();
    let (radix, digits) = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        (16, h)
    } else if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        (2, b)
    } else if t.len() > 1 && t.starts_with('0') {
        (8, &t[1..])
    } else {
        (10, t.as_str())
    };
    if digits.is_empty() {
        return None;
    }
    i64::from_str_radix(digits, radix).ok()
}

/// Extract the inner text of a Java `string_literal` or
/// `character_literal` (quotes stripped, escapes unprocessed —
/// matching the Go frontend's convention). Returns `None` for
/// literals containing interpolation fragments.
fn java_string(text: &str) -> Option<String> {
    let t = text.trim();
    if t.starts_with("\"\"\"") {
        // Text block: strip the opening/closing triple quote.
        return t
            .strip_prefix("\"\"\"")
            .and_then(|s| s.strip_suffix("\"\"\""))
            .map(|s| s.to_string());
    }
    let quote = t.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let close = quote;
    t.strip_prefix(quote)
        .and_then(|s| s.strip_suffix(close))
        .map(|s| s.to_string())
}

/// The value operand of a `return_statement`: its `value` field when
/// present, else the first named child that is not `;`/`comment`.
/// `None` for a bare `return`.
fn return_operand(node: Node) -> Option<Node> {
    if let Some(v) = node.child_by_field_name("value") {
        return Some(v);
    }
    node.named_children(&mut node.walk())
        .find(|c| c.kind() != ";" && c.kind() != "comment")
}

/// Summarize an expression for [`CallRecord`] arguments/receivers and
/// [`ReturnValue`] operands via [`rhs_value`].
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    rhs_value(node, source).map(def_to_expr)
}

/// Build a [`CallRecord`] for a Java call node: `method_invocation`
/// (`name(...)`, `recv.name(...)`), `object_creation_expression`
/// (`new T(...)` — a constructor call), or
/// `explicit_constructor_invocation` (`this(...)`/`super(...)`).
/// Method calls set `method` and summarize the receiver separately;
/// arguments keep positional alignment with `None` for
/// unsummarizable arguments. Method references (`x::y`) are not
/// modeled.
fn java_call_record(node: Node, source: &str) -> Option<CallRecord> {
    let mut method = false;
    let mut receiver = None;
    let mut callee = String::new();
    let args_node;
    match node.kind() {
        "method_invocation" => {
            callee = node
                .child_by_field_name("name")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            if let Some(object) = node.child_by_field_name("object") {
                method = true;
                receiver = expr_summary(object, source);
            }
            args_node = node.child_by_field_name("arguments");
        }
        "object_creation_expression" => {
            // The constructed type is the first named child that is
            // not the argument list, an anonymous class body, or
            // type/annotation syntax.
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                match child.kind() {
                    "argument_list" | "class_body" | "annotation" | "marker_annotation"
                    | "type_arguments" | "dimensions" | "dimensions_expr"
                    | "primary_expression" => {}
                    _ => {
                        callee = node_text(&child, source).to_string();
                        break;
                    }
                }
            }
            args_node = node.child_by_field_name("arguments");
        }
        "explicit_constructor_invocation" => {
            callee = node
                .child_by_field_name("constructor")
                .map(|n| node_text(&n, source).to_string())
                .unwrap_or_default();
            args_node = node.child_by_field_name("arguments");
        }
        _ => return None,
    }
    if callee.is_empty() {
        return None;
    }
    let mut args = Vec::new();
    if let Some(arglist) = args_node {
        for arg in arglist.named_children(&mut arglist.walk()) {
            if arg.kind() == "," || arg.kind() == ";" {
                continue;
            }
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

/// Collect [`CallRecord`]s from a subtree: every call node
/// contributes one record and the walk descends into it so nested
/// calls (arguments, receivers) record separately. `lambda_expression`
/// interiors and nested function-like/type declarations are separate
/// scopes (own graphs or unmodeled) and are not descended into.
fn collect_java_call_records(node: Node, source: &str, out: &mut Vec<CallRecord>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "method_invocation" | "object_creation_expression" | "explicit_constructor_invocation" => {
            if let Some(rec) = java_call_record(node, source) {
                out.push(rec);
            }
        }
        "lambda_expression"
        | "method_declaration"
        | "constructor_declaration"
        | "compact_constructor_declaration"
        | "class_body"
        | "interface_body"
        | "enum_body"
        | "annotation_type_body" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_java_call_records(child, source, out);
    }
}

/// The `::`-joined names of enclosing type declarations for a
/// function-like node — the `container` half of the entity suffix
/// used by `FunctionCalls` (`container::name`). Mirrors the scope
/// stack [`crate::java::JavaFile::call_sites`] builds: only type
/// declarations contribute scopes, and nested types qualify
/// (`Outer::Inner::m`). Returns `None` at file scope (interfaces and
/// annotations included — their members still qualify).
fn scope_qualifier(func: Node, source: &str) -> Option<String> {
    let mut scopes = Vec::new();
    let mut cur = func.parent();
    while let Some(n) = cur {
        if is_type_decl(n.kind()) {
            let name = type_decl_name(&n, source);
            if !name.is_empty() {
                scopes.push(name);
            }
        }
        cur = n.parent();
    }
    scopes.reverse();
    if scopes.is_empty() {
        None
    } else {
        Some(scopes.join("::"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use strata_core::dataflow::{dead_stores, reaching_definitions};

    fn parse_str(src: &str) -> JavaFile {
        JavaFile::parse_str(PathBuf::from("T.java"), src.to_string())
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
    fn extracts_graphs_for_methods_and_lambdas() {
        let src = "class T {\n    void a() { int x = 1; }\n    int b(int p) { return p; }\n    T() {}\n    void c() { Runnable r = () -> a(); }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        for name in ["a", "b", "T", "c"] {
            graph_for(&graphs, name);
        }
        assert!(graphs.iter().any(|g| g.name.starts_with("<lambda@")));
        for g in &graphs {
            for &s in g.blocks.iter().flat_map(|b| &b.successors) {
                assert!(s < g.blocks.len());
            }
        }
    }

    #[test]
    fn params_locals_and_assignments() {
        let src = "class T {\n    void m(int a, String... rest) {\n        int x = a;\n        x += 2;\n        int y = x * 3;\n        x++;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let defs = all_defs(g);
        for v in ["a", "rest", "x", "y"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        let uses = all_uses(g);
        assert!(uses.contains(&"a"));
        assert!(uses.contains(&"x"));
    }

    #[test]
    fn field_method_and_type_names_are_not_uses() {
        let src = "class T {\n    int field;\n    void m() {\n        this.field = compute(field);\n        System.out.println(field);\n        T t = new T();\n        t.field = 1;\n    }\n    int compute(int x) { return x; }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let uses = all_uses(g);
        // `field` (bare identifier operand) and `t` (receiver of the
        // member write) are uses; `this` is not; member names
        // (`println`, `out`, `field` in `a.b` position) and type names
        // (`T`, `System` when it parses as a type) are not, and method
        // names (`compute`) are not variable uses.
        assert!(uses.contains(&"field"));
        assert!(uses.contains(&"t"));
        assert!(!uses.contains(&"println"));
        assert!(!uses.contains(&"out"));
        assert!(!uses.contains(&"compute"));
    }

    #[test]
    fn if_else_and_loops_build_branches() {
        let src = "class T {\n    int f(int x) {\n        if (x > 0) { return 1; } else if (x < 0) { return -1; }\n        int s = 0;\n        for (int i = 0; i < 3; i++) { s += i; }\n        for (String n : names()) { s += n.length(); }\n        while (s > 10) { s--; }\n        do { s++; } while (s < 0);\n        return s;\n    }\n    java.util.List<String> names() { return null; }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        for v in ["x", "s", "i", "n"] {
            assert!(defs.contains(&v), "missing def {v}");
        }
        // Back edges exist (loops).
        assert!(g
            .blocks
            .iter()
            .any(|b| b.successors.iter().any(|&s| s <= b.id)));
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    #[test]
    fn switch_fallthrough_and_arrow_rules() {
        let src = "class T {\n    int f(int x) {\n        int r = 0;\n        switch (x) {\n            case 1:\n                r = 10;\n            case 2:\n                r = 20;\n                break;\n            default:\n                r = -1;\n        }\n        switch (x) {\n            case 1 -> r = 100;\n            case 2 -> { r = 200; }\n            default -> r = -2;\n        }\n        return r;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"r"));
        // Both switch heads branch; joins converge before return.
        assert!(g.blocks.iter().any(|b| b.successors.len() >= 2));
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    #[test]
    fn try_catch_finally_reaches_handlers() {
        let src = "class T {\n    void m() {\n        try (AutoCloseable ac = open()) {\n            work(ac);\n        } catch (IOException e) {\n            handle(e);\n        } finally {\n            cleanup();\n        }\n    }\n    AutoCloseable open() { return null; }\n    void work(AutoCloseable a) {}\n    void handle(Exception e) {}\n    void cleanup() {}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let defs = all_defs(g);
        assert!(defs.contains(&"ac"));
        assert!(defs.contains(&"e"));
        // Method names are not variable uses; the resource binding
        // `ac` and catch parameter `e` are the data-flow names.
        let uses = all_uses(g);
        for v in ["ac", "e"] {
            assert!(uses.contains(&v), "missing use {v}");
        }
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
    }

    #[test]
    fn labeled_break_and_continue() {
        let src = "class T {\n    void m() {\n        outer: for (int i = 0; i < 3; i++) {\n            for (int j = 0; j < 3; j++) {\n                if (j == 1) continue outer;\n                if (i == 2) break outer;\n            }\n        }\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        // Labeled jumps must not leave dangling successors.
        for b in &g.blocks {
            for &s in &b.successors {
                assert!(s < g.blocks.len());
            }
        }
    }

    #[test]
    fn lambda_captures_count_as_enclosing_uses() {
        let src = "class T {\n    void m() {\n        int cap = 1;\n        Runnable r = () -> { use(cap); };\n    }\n    void use(int x) {}\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let m = graph_for(&graphs, "m");
        // `cap` is captured by the lambda: it appears as a use of `m`
        // with no reaching definition inside the lambda graph.
        let uses = all_uses(m);
        assert!(uses.contains(&"cap"));
        let lambda = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        let lambda_uses = all_uses(lambda);
        assert!(lambda_uses.contains(&"cap"));
    }

    #[test]
    fn constant_propagation_folds_literals() {
        let src = "class T {\n    int f() {\n        int a = 2 + 3 * 4;\n        int b = a - 1;\n        boolean c = a > 10 && b < 20;\n        return b;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let results = strata_core::dataflow::constant_propagation(g);
        assert!(!results.is_empty());
    }

    /// `null` lowers to `ConstValue::Null` so `null-analysis` can prove
    /// definitely-null uses (roadmap 2D/D6 item 4).
    #[test]
    fn null_literal_records_null_value() {
        let src =
            "class T {\n    Object f() {\n        Object x = null;\n        return x;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let def_value = |var: &str| {
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .find(|d| d.variable == var)
                .and_then(|d| d.value.clone())
        };
        assert_eq!(def_value("x"), Some(DefValue::Const(ConstValue::Null)));
    }

    #[test]
    fn dead_store_analysis_runs() {
        let src = "class T {\n    void m() {\n        int dead = 1;\n        int live = 2;\n        System.out.println(live);\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let dead = dead_stores(g);
        assert!(dead
            .iter()
            .any(|d| d.variable == "dead" || format!("{d:?}").contains("dead")));
    }

    #[test]
    fn params_qualifier_and_returns_recorded() {
        let src = "class T {\n    int add(int a, int b) {\n        return a + b;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "add");
        assert_eq!(g.params, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(g.qualifier.as_deref(), Some("T::add"));
        let returns: Vec<&ReturnValue> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.returns.iter())
            .collect();
        assert_eq!(returns.len(), 1);
        assert!(returns[0].expr.is_some());
        assert!(!returns[0].unit);
    }

    #[test]
    fn bare_return_is_unit_exit() {
        let src = "class T {\n    void m(boolean c) {\n        if (c) { return; }\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let returns: Vec<&ReturnValue> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.returns.iter())
            .collect();
        assert_eq!(returns.len(), 1);
        assert!(returns[0].unit);
        assert!(returns[0].expr.is_none());
    }

    #[test]
    fn calls_recorded_with_receiver_and_args() {
        let src = "class T {\n    int add(int a, int b) { return a + b; }\n    int m(T other, int x) {\n        int y = add(x, 1);\n        return other.add(y, 2);\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        let calls: Vec<&CallRecord> = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.calls.iter())
            .collect();
        assert_eq!(calls.len(), 2);
        // `add(x, 1)`: path call, positional args.
        assert_eq!(calls[0].callee, "add");
        assert!(!calls[0].method);
        assert_eq!(calls[0].args.len(), 2);
        // `other.add(y, 2)`: receiver call; receiver summarized as Var.
        assert_eq!(calls[1].callee, "add");
        assert!(calls[1].method);
        assert_eq!(calls[1].receiver, Some(Expr::Var("other".to_string())));
        assert_eq!(calls[1].args.len(), 2);
    }

    #[test]
    fn nested_type_qualifier_and_lambda_params() {
        let src = "class Outer {\n    class Inner {\n        void m(int p) {}\n    }\n    void n() {\n        java.util.function.IntUnaryOperator f = (q) -> q + 1;\n    }\n}\n";
        let f = parse_str(src);
        let graphs = function_graphs(&f);
        let m = graph_for(&graphs, "m");
        assert_eq!(m.qualifier.as_deref(), Some("Outer::Inner::m"));
        let n = graph_for(&graphs, "n");
        assert_eq!(n.qualifier.as_deref(), Some("Outer::n"));
        let lambda = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        assert_eq!(lambda.params, vec!["q".to_string()]);
        assert_eq!(lambda.qualifier, None);
        assert!(lambda.function_id.is_none());
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str("class T {\n    int m(int p) { return p; }\n}\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        assert_eq!(g.function_id.as_deref(), Some("function:T.java::T::m"));
    }

    /// `try`/`catch` handler edges are recorded as `error_edges`
    /// (capability X9 producers).
    #[test]
    fn try_catch_records_error_edges() {
        let f = parse_str(
            "class T {\n    void m() {\n        try {\n            g();\n        } catch (Exception e) {\n            h();\n        }\n    }\n}",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "m");
        assert!(!g.error_edges.is_empty());
        // The catch parameter binds a definition at the handler
        // entry — every error edge targets that block.
        let handler = g
            .blocks
            .iter()
            .find(|b| {
                b.statements
                    .iter()
                    .any(|s| s.defs.iter().any(|d| d.variable == "e"))
            })
            .expect("handler block");
        assert!(g.error_edges.iter().all(|e| e.to == handler.id));
    }

    #[test]
    fn for_clause_records_induction_bounds() {
        let f = parse_str(
            "class T {\n\tint f(int n) {\n\t\tint s = 0;\n\t\tfor (int i = 0; i < n; i++) {\n\t\t\ts += i;\n\t\t}\n\t\treturn s;\n\t}\n}\n",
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
        for (src, inclusive) in [
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = 0; i <= n; i += 2) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
                true,
            ),
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = 0; i < n; i = i + 3) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
                false,
            ),
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = 0; i < n; ++i) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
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
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = n; i > 0; i--) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
                false,
            ),
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (int i = n; i >= 0; i -= 2) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
                true,
            ),
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = n; i > 0; i = i - 1) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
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
        }
    }

    #[test]
    fn for_clause_flipped_comparison_records_induction() {
        // `n > i` ≡ `i < n` (ascending); `0 <= i` ≡ `i >= 0`
        // (descending) — the variable may sit on either side.
        for (src, descending, inclusive) in [
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = 0; n > i; i++) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
                false,
                false,
            ),
            (
                "class T {\n\tvoid f(int n) {\n\t\tfor (i = n; 0 <= i; i--) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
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
                "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i < n) {\n\t\t\tg(i);\n\t\t\ti++;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                false,
                false,
            ),
            (
                "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i <= n) {\n\t\t\tg(i);\n\t\t\ti += 2;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                false,
                true,
            ),
            (
                "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i < n) {\n\t\t\tg(i);\n\t\t\ti = i + 3;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                false,
                false,
            ),
            (
                "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (i > 0) {\n\t\t\tg(i);\n\t\t\ti--;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                true,
                false,
            ),
            (
                "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (i >= 0) {\n\t\t\tg(i);\n\t\t\ti -= 2;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                true,
                true,
            ),
            (
                "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (i > 0) {\n\t\t\tg(i);\n\t\t\ti = i - 1;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                true,
                false,
            ),
            // Flipped: `n > i` ≡ `i < n` (ascending).
            (
                "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (n > i) {\n\t\t\tg(i);\n\t\t\ti++;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
                false,
                false,
            ),
            // Flipped: `0 < i` ≡ `i > 0` (descending).
            (
                "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (0 < i) {\n\t\t\tg(i);\n\t\t\ti--;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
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
            "class T {\n\tint f(int n) {\n\t\tint i = 1;\n\t\twhile (i < n) {\n\t\t\tg(i);\n\t\t\ti *= 2;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // Descending condition with an ascending step.
            "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (i > 0) {\n\t\t\tg(i);\n\t\t\ti++;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // `i = k - i` is not a monotone step.
            "class T {\n\tint f(int n) {\n\t\tint i = n;\n\t\twhile (i > 0) {\n\t\t\tg(i);\n\t\t\ti = 10 - i;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // A use after the update could observe the post-step
            // value.
            "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i < n) {\n\t\t\ti++;\n\t\t\tg(i);\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // Two updates in the region are not a single step.
            "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i < n) {\n\t\t\tg(i);\n\t\t\ti++;\n\t\t\ti++;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // Non-constant step.
            "class T {\n\tint f(int n, int k) {\n\t\tint i = 0;\n\t\twhile (i < n) {\n\t\t\tg(i);\n\t\t\ti += k;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
            // `!=` is not a range bound.
            "class T {\n\tint f(int n) {\n\t\tint i = 0;\n\t\twhile (i != n) {\n\t\t\tg(i);\n\t\t\ti++;\n\t\t}\n\t\treturn i;\n\t}\n}\n",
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
            "class T {\n\tvoid f(int n) {\n\t\tfor (i = n; i > 0; i++) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
            // `i = k - i` is not a monotone step.
            "class T {\n\tvoid f(int n) {\n\t\tfor (i = n; i > 0; i = 10 - i) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
            // `!=` condition is not a range bound.
            "class T {\n\tvoid f(int n) {\n\t\tfor (i = 0; i != n; i++) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
            // Non-constant step.
            "class T {\n\tvoid f(int n, int k) {\n\t\tfor (i = 0; i < n; i += k) {\n\t\t\tg(i);\n\t\t}\n\t}\n}\n",
            // Enhanced for is not a clause loop.
            "class T {\n\tvoid f(int[] xs) {\n\t\tfor (int x : xs) {\n\t\t\tg(x);\n\t\t}\n\t}\n}\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }
}
