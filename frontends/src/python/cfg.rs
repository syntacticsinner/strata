//! Control-flow graph extraction for Python function bodies.
//!
//! Lowers each `function_definition` (module-level functions, methods,
//! and nested functions) into a `strata_core::dataflow::FunctionGraph`
//! for data-flow analyses such as reaching definitions and dead-store
//! detection — the Python counterpart of `rust::cfg`.
//!
//! # Supported subset
//!
//! - Statements: assignments (`=` and `:=` walrus, augmented `+=`
//!   etc., chained and annotated), expression statements, `return`,
//!   `raise`, `assert`, `del`, `exec`/`print`, `import`/`from ...
//!   import` (bound names are modeled as definitions), `pass`,
//!   `break`/`continue`
//! - Control flow: `if`/`elif`/`else`, `for`/`else`, `while`/`else`,
//!   `try`/`except`/`else`/`finally`, `with ... as`, `match`/`case`
//! - `x = a if c else b`: a conditional expression in simple
//!   assignment RHS position lowers to real branches — the condition
//!   is evaluated once up front (recording a [`BranchGuard`]), then
//!   each arm binds the target with that arm's [`DefValue`] summary,
//!   so `x = 1 if c else 2` gives `x ∈ [1, 2]` under interval
//!   analysis; nested conditionals inside the arms, non-identifier
//!   targets, and augmented assignments stay flat
//! - Branch guards: `if`/`elif`/`while` conditions that [`rhs_value`]
//!   summarizes record [`BranchGuard`]s on their outgoing edges
//!   (negated on the false edge) for the `branch-pruning` analysis
//! - `class` definitions: the name binds a definition; header
//!   arguments and top-level body statements contribute uses
//! - `def` statements (incl. `decorated_definition`s): the name binds
//!   a definition; parameter defaults and parameter/return
//!   annotations contribute uses — bodies stay unanalyzed (each
//!   `def`/`lambda` still gets its own graph)
//! - Function parameters (incl. defaults, annotations, `*args`/`**kwargs`)
//!   are entry-block definitions; default values and annotations are
//!   modeled as uses
//!
//! # Known limitations (recorded as analysis assumptions)
//!
//! - Lambda bodies lower to their own `<lambda@LINE:COL>` graphs:
//!   parameters are entry definitions, `:=` targets bind in the
//!   lambda's own scope, and the single-expression body contributes
//!   uses and walrus definitions (captured variables are uses
//!   without definitions). Free variables used inside a lambda also
//!   count as uses of the enclosing function (computed from the
//!   lambda graph's reaching definitions). Nested `def` bodies are
//!   not analyzed as part of the enclosing function (each `def`
//!   still gets its own graph); identifiers inside them are not
//!   uses.
//!   `class` bodies contribute uses evaluated at class-creation
//!   time: the class name binds a local definition, base-class and
//!   keyword header arguments plus each top-level body statement's
//!   expressions are uses, while bindings inside the body become
//!   class attributes rather than local definitions.
//!   Decorator expressions on `decorated_definition`s do contribute
//!   uses (they evaluate at definition time), and the decorated
//!   `def`/`class` binds its name like an undecorated statement
//! - `try`/`except` is approximated at block granularity: an exception
//!   may be raised at any statement, so handlers are reachable from
//!   every block created inside the try body; `else` runs on normal
//!   completion;
//!   `finally` statements are appended after the join for
//!   normal-completion paths, and `return`/`raise`/`break`/
//!   `continue` exits run enclosing `finally` bodies first
//!   (innermost to outermost; `break`/`continue` run only the
//!   finallys inside their target loop)
//! - `match` case patterns bind capture names (capture, `*`/`**`
//!   splats, `as` aliases, class/keyword/dict sub-patterns); match
//!   success is not evaluated — a no-match path to the join is assumed
//! - Comprehension loop targets are not definitions (comprehension-
//!   local scope); other identifiers inside comprehensions are uses
//! - `global`/`nonlocal` declarations are no-ops; `from __future__
//!   import ...` binds nothing; `type` alias statements contribute
//!   their RHS type expression as uses but bind no definition
//! - Type annotations are counted as uses (they may not evaluate at
//!   runtime for locals)
//! - Variable identity is by name only (see `core::dataflow`)

use std::collections::BTreeSet;

use strata_core::dataflow::{
    prune_unreachable_edges, reaching_definitions, swap_cmp, BasicBlock, BinOp, BranchGuard,
    CallRecord, ConstValue, DefId, DefValue, Definition, ErrorEdge, Expr, ExprUse, FunctionGraph,
    LoopInduction, LoopRegion, ReturnValue, SourcePos, Statement, UnOp, VariableUse,
};
use tree_sitter::{Node, Tree};

use super::{node_text, PythonFile};
use crate::depth::DepthGuard;

/// Assumptions under which CFGs (and therefore data-flow results) are
/// produced. Attach these to fact-store provenance.
pub const PYTHON_CFG_ASSUMPTIONS: &[&str] = &[
    "lambda bodies lower to separate <lambda@LINE:COL> graphs whose free variables count as uses of the enclosing function; nested def bodies lower to their own graphs (skipped within the enclosing function's CFG); def/class names bind definitions and decorator expressions, parameter defaults, and annotations contribute uses; class bodies contribute creation-time uses (body bindings become class attributes)",
    "try/except is approximated at block granularity: handlers reachable from every try-body block (recorded as error_edges for error-path analysis); finally runs on normal completion and on modeled exits (return/raise run all enclosing finallys, break/continue run finallys inside their target loop)",
    "match success is not evaluated; all cases plus a no-match path remain reachable",
    "conditional expressions (a if c else b) lower to branches only as simple assignment RHS; nested conditionals, other value positions, and non-identifier/augmented targets stay flat",
    "comprehension loop targets are not definitions",
    "global/nonlocal declarations are no-ops; type alias statements contribute RHS uses but bind no definition",
    "type annotations are counted as uses",
    "variable identity is by name only",
];

/// Extract a CFG for every function definition in the file, in source
/// order. Methods and nested functions are included; the graph `name`
/// is the bare function name.
pub fn function_graphs(file: &PythonFile) -> Vec<FunctionGraph> {
    let mut graphs = Vec::new();
    let mut stack = vec![file.tree.root_node()];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_definition" => {
                graphs.push(build_function(&file.source, node, &file.tree));
            }
            // The `lambda` keyword token is anonymous but shares the
            // named expression node's kind; only the named node gets
            // a graph.
            "lambda" if node.is_named() => {
                graphs.push(build_lambda(&file.source, node, &file.tree));
            }
            _ => {}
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

fn pos_of(node: &Node) -> SourcePos {
    let p = node.start_position();
    SourcePos {
        row: p.row,
        col: p.column,
    }
}

fn build_function(source: &str, func: Node, tree: &Tree) -> FunctionGraph {
    let name = func
        .child_by_field_name("name")
        .map(|n| node_text(&n, source).to_string())
        .unwrap_or_else(|| "<anonymous>".to_string());

    let mut b = CfgBuilder::new(source, tree);
    let entry = b.new_block();
    b.current = Some(entry);

    // Parameters are definitions at function entry, in order —
    // recorded on the graph for interprocedural summaries (2D/D4).
    // One statement per parameter preserves left-to-right default
    // evaluation (`def f(a, b=a)`).
    let mut params = Vec::new();
    if let Some(param_list) = func.child_by_field_name("parameters") {
        let mut cursor = param_list.walk();
        for param in param_list.named_children(&mut cursor) {
            match param.kind() {
                // `*`/`/` separators are not parameters.
                "keyword_separator" | "positional_separator" | "comment" => continue,
                _ => params.push(
                    param_name(param, source).unwrap_or_else(|| format!("<param{}>", params.len())),
                ),
            }
            let (uses, mut defs) = b.param_parts(param);
            // `x = x` keeps the incoming environment value so
            // interprocedural summary seeds reach return expressions.
            if let Some(first) = defs.first_mut() {
                first.value = Some(DefValue::Var(first.variable.clone()));
            }
            let expr_uses = b.expr_uses_of(param);
            if !uses.is_empty()
                || !defs.is_empty()
                || !expr_uses.is_empty()
                || !b.pending_calls.is_empty()
            {
                b.emit(Statement {
                    uses,
                    expr_uses,
                    defs,

                    ..Default::default()
                });
            }
        }
    }

    // Return-type annotation evaluates at definition time.
    if let Some(ret) = func.child_by_field_name("return_type") {
        let uses = b.uses_of(ret);
        let expr_uses = b.expr_uses_of(ret);
        if !uses.is_empty() || !expr_uses.is_empty() || !b.pending_calls.is_empty() {
            b.emit(Statement {
                uses,
                expr_uses,
                defs: vec![],

                ..Default::default()
            });
        }
    }

    if let Some(body) = func.child_by_field_name("body") {
        b.gen_seq(body);
    }

    let qualifier = scope_qualifier(func, source).map(|c| format!("{c}::{name}"));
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

/// Build a graph for a `lambda` expression. Parameters are entry
/// definitions; the body is a single expression contributing uses, so
/// the graph is entry → one statement. Named `<lambda@LINE:COL>`.
fn build_lambda(source: &str, lambda: Node, tree: &Tree) -> FunctionGraph {
    let p = lambda.start_position();
    let name = format!("<lambda@{}:{}>", p.row + 1, p.column + 1);

    let mut b = CfgBuilder::new(source, tree);
    let entry = b.new_block();
    b.current = Some(entry);

    if let Some(params) = lambda.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for param in params.named_children(&mut cursor) {
            let (uses, defs) = b.param_parts(param);
            let expr_uses = b.expr_uses_of(param);
            if !uses.is_empty()
                || !defs.is_empty()
                || !expr_uses.is_empty()
                || !b.pending_calls.is_empty()
            {
                b.emit(Statement {
                    uses,
                    expr_uses,
                    defs,

                    ..Default::default()
                });
            }
        }
    }

    if let Some(body) = lambda.child_by_field_name("body") {
        // `:=` targets bind in the lambda's own scope (they do not
        // leak to the enclosing function), so they are defs of this
        // graph; walruses inside nested lambdas/defs belong to those
        // scopes and are skipped by `collect_walrus`.
        let uses = b.uses_of(body);
        let expr_uses = b.expr_uses_of(body);
        let defs = b.walrus_defs_of(body);
        if !uses.is_empty()
            || !expr_uses.is_empty()
            || !defs.is_empty()
            || !b.pending_calls.is_empty()
        {
            b.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
        }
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

struct LoopCtx {
    break_target: usize,
    continue_target: usize,
    /// `finally_stack` depth when the loop was entered: `break`/
    /// `continue` run only the `finally` bodies pushed inside the
    /// loop, not those enclosing it.
    finally_depth: usize,
}

struct CfgBuilder<'a, 't> {
    source: &'a str,
    /// Parse tree, used to re-locate `finally` bodies for exiting
    /// paths (stored as byte ranges to avoid threading node
    /// lifetimes through every generator).
    tree: &'t Tree,
    blocks: Vec<BasicBlock>,
    /// Fallthrough block; `None` means the current path is dead
    /// (ended by `return`/`raise`/`break`/`continue`).
    current: Option<usize>,
    next_def: usize,
    loop_stack: Vec<LoopCtx>,
    /// `finally` clauses enclosing the current position, outermost
    /// first, tagged by the try's body block id and stored as byte
    /// ranges (re-located via `tree` on exit) so each `try` removes
    /// its own entry even if an exiting path already consumed it.
    finally_stack: Vec<(usize, tree_sitter::Range)>,
    /// Conditional edges annotated with their guard expressions
    /// (roadmap 2.2 branch guards), consumed by `branch-pruning`.
    branches: Vec<BranchGuard>,
    /// Exception-flow edges (capability X9): try-body → handler
    /// edges recorded by [`Self::gen_try`].
    error_edges: Vec<ErrorEdge>,
    /// Blocks where an uncaught `raise` terminates the path (X9
    /// propagation exits): the live block after `run_finally_exits`,
    /// so a `raise` inside `try`/`finally` marks the post-finally
    /// point and a `return` inside `finally` (which suppresses the
    /// exception) marks nothing.
    propagation_exits: BTreeSet<usize>,
    /// Call records collected by [`Self::uses_of`] since the last
    /// emitted statement; drained into `Statement::calls` by
    /// [`Self::emit`] (interprocedural summaries, roadmap 2D/D4).
    pending_calls: Vec<CallRecord>,
    /// Canonical loop-induction bounds recognized at lowering time
    /// (capability X10): `for i in range(...)` loops.
    inductions: Vec<LoopInduction>,
}

impl<'a, 't> CfgBuilder<'a, 't> {
    fn new(source: &'a str, tree: &'t Tree) -> Self {
        CfgBuilder {
            source,
            tree,
            blocks: Vec::new(),
            current: None,
            next_def: 0,
            loop_stack: Vec::new(),
            finally_stack: Vec::new(),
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

    /// Process all named children of a block-like node in order.
    fn gen_seq(&mut self, container: Node) {
        let mut cursor = container.walk();
        for child in container.named_children(&mut cursor) {
            if self.current.is_none() {
                // Dead fallthrough: lower remaining siblings into an
                // unreachable orphan block so post-`return` dead code
                // stays visible to `unreachable-blocks` (edges leaving
                // unreachable blocks are pruned afterwards).
                self.current = Some(self.new_block());
            }
            self.gen_node(child);
        }
    }

    fn gen_node(&mut self, node: Node) {
        match node.kind() {
            "expression_statement" => self.gen_expr_statement(node),
            "assignment" | "augmented_assignment" => self.gen_assign(node),
            "if_statement" => self.gen_if(node),
            "for_statement" => self.gen_for(node),
            "while_statement" => self.gen_while(node),
            "try_statement" => self.gen_try(node),
            "with_statement" => self.gen_with(node),
            "match_statement" => self.gen_match(node),
            "return_statement" => {
                self.gen_return(node);
                // `return` exits the function: every enclosing
                // `finally` runs first (innermost to outermost).
                self.run_finally_exits(0);
                self.current = None;
            }
            "raise_statement" => {
                self.emit_expr_stmt(node);
                self.run_finally_exits(0);
                // Uncaught `raise` is a propagation exit (X9); a
                // `return`/`raise` inside `finally` already killed
                // the path, so `current` is `None` and nothing is
                // marked — matching the exception-suppression
                // semantics.
                if let Some(b) = self.current {
                    self.propagation_exits.insert(b);
                }
                self.current = None;
            }
            "break_statement" | "continue_statement" => self.gen_jump(node),
            "import_statement" | "import_from_statement" => {
                let defs = self.import_defs(node);
                if !defs.is_empty() {
                    self.emit(Statement {
                        uses: vec![],
                        defs,
                        ..Default::default()
                    });
                }
            }
            "assert_statement" | "delete_statement" | "exec_statement" | "print_statement" => {
                self.emit_expr_stmt(node)
            }
            "decorated_definition" => {
                // Decorator expressions evaluate at definition time;
                // the decorated `def`/`class` then binds its name like
                // an undecorated statement (bodies stay unanalyzed).
                let uses = self.decorator_uses(node);
                let expr_uses = self.decorator_expr_uses(node);
                if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                    self.emit(Statement {
                        uses,
                        expr_uses,
                        defs: vec![],

                        ..Default::default()
                    });
                }
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    match child.kind() {
                        "function_definition" => self.gen_function_stmt(child),
                        "class_definition" => self.gen_class(child),
                        _ => {}
                    }
                }
            }
            "function_definition" => self.gen_function_stmt(node),
            "class_definition" => self.gen_class(node),
            "type_alias_statement" => {
                // `type X = T`: the RHS type expression's identifiers
                // are uses (consistent with annotations); the alias
                // name itself is not a definition.
                if let Some(right) = node.child_by_field_name("right") {
                    self.emit_expr_stmt(right);
                }
            }
            // pass, global, nonlocal, future imports, nested
            // def bodies: no CFG effect.
            _ => {}
        }
    }

    /// An `expression_statement`: either a single assignment (handled
    /// structurally) or a comma-separated expression list.
    fn gen_expr_statement(&mut self, node: Node) {
        let mut cursor = node.walk();
        let first = node.named_children(&mut cursor).next();
        match first.map(|n| n.kind()) {
            Some("assignment") | Some("augmented_assignment") => {
                if let Some(a) = first {
                    self.gen_assign(a);
                }
            }
            _ => self.emit_expr_stmt(node),
        }
    }

    /// Emit a statement recording all uses (and walrus defs) in the
    /// node's expression subtree.
    fn emit_expr_stmt(&mut self, node: Node) {
        let uses = self.uses_of(node);
        let expr_uses = self.expr_uses_of(node);
        let defs = self.walrus_defs_of(node);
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

    /// `x = e`, `x: T = e`, `x += e`, and chained `a = b = e`.
    fn gen_assign(&mut self, node: Node) {
        // `x = a if c else b`: the conditional expression lowers to
        // real branches with per-arm `DefValue`s when the target is
        // a single identifier.
        if let Some(right) = node.child_by_field_name("right") {
            if right.kind() == "conditional_expression" && self.gen_conditional_assign(node, right)
            {
                return;
            }
        }
        let (uses, defs) = self.assign_parts(node);
        let expr_uses = self.expr_uses_of(node);
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// `x = <consequence> if <condition> else <alternative>`: real
    /// branches — the condition's uses evaluate once up front, then
    /// guarded edges pick between two arm blocks that each bind the
    /// target with that arm's [`DefValue`] summary. Returns `false`
    /// for augmented/chained assignments, non-identifier targets,
    /// dead paths, and malformed conditionals (the caller then takes
    /// the flat path). Nested conditionals inside the arms stay
    /// flat, matching the documented value-position subset.
    fn gen_conditional_assign(&mut self, node: Node, right: Node) -> bool {
        if node.kind() == "augmented_assignment" || self.current.is_none() {
            return false;
        }
        let Some(left) = node.child_by_field_name("left") else {
            return false;
        };
        if !matches!(left.kind(), "identifier" | "keyword_identifier") {
            return false;
        }
        // `conditional_expression` children are positional:
        // [if-true value, condition, else value].
        let children: Vec<Node> = right.named_children(&mut right.walk()).collect();
        let [cons, cond, alt] = children.as_slice() else {
            return false;
        };
        let (cons, cond, alt) = (*cons, *cond, *alt);

        // The annotation (`x: T = ...`) evaluates before the value.
        if let Some(ty) = node.child_by_field_name("type") {
            let uses = self.uses_of(ty);
            if !uses.is_empty() || !self.pending_calls.is_empty() {
                self.emit(Statement {
                    uses,
                    expr_uses: vec![],
                    defs: vec![],

                    ..Default::default()
                });
            }
        }

        let c = self.current.unwrap();
        // Condition uses (and walrus bindings) evaluate once, before
        // the split; its value decides which arm runs.
        self.emit_expr_stmt(cond);
        let then_b = self.new_block();
        let else_b = self.new_block();
        let join = self.new_block();
        self.cond_edges(c, Some(cond), then_b, else_b);

        for (arm_b, arm) in [(then_b, cons), (else_b, alt)] {
            self.current = Some(arm_b);
            let mut d = self.def(node_text(&left, self.source), pos_of(&left));
            d.value = rhs_value(arm, self.source);
            d.rhs_is_call = is_bare_call(arm);
            let mut defs = self.walrus_defs_of(arm);
            defs.push(d);
            let uses = self.uses_of(arm);
            let expr_uses = self.expr_uses_of(arm);
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }
        }
        self.current = Some(join);
        true
    }

    /// Collect uses and definitions for an assignment subtree,
    /// recursing into chained right-hand sides.
    fn assign_parts(&mut self, node: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Default::default();
        }
        let mut uses = Vec::new();
        let mut defs = Vec::new();

        let augmented = node.kind() == "augmented_assignment";
        if let Some(left) = node.child_by_field_name("left") {
            if augmented && matches!(left.kind(), "identifier" | "keyword_identifier") {
                // `x += e` reads x before redefining it.
                let name = node_text(&left, self.source).to_string();
                uses.push(VariableUse {
                    variable: name.clone(),
                    pos: pos_of(&left),
                });
                let mut d = self.def(&name, pos_of(&left));
                // Record the spelled-out `x <op> e` value for
                // arithmetic compound assigns so they feed constant
                // propagation and satisfy induction update shapes.
                if let Some(bop) = node
                    .children(&mut node.walk())
                    .find(|c| !c.is_named())
                    .and_then(|op| aug_assign_op(node_text(&op, self.source)))
                {
                    if let Some(re) = node
                        .child_by_field_name("right")
                        .and_then(|r| expr_summary(r, self.source))
                    {
                        d.value = Some(DefValue::Expr(Expr::Binary {
                            op: bop,
                            lhs: Box::new(Expr::Var(name)),
                            rhs: Box::new(re),
                        }));
                    }
                }
                defs.push(d);
            } else {
                let (u, d) = self.lhs_parts(left);
                uses.extend(u);
                defs.extend(d);
            }
        }
        if let Some(ty) = node.child_by_field_name("type") {
            uses.extend(self.uses_of(ty));
        }
        if let Some(right) = node.child_by_field_name("right") {
            if matches!(right.kind(), "assignment" | "augmented_assignment") {
                let (u, d) = self.assign_parts(right);
                uses.extend(u);
                defs.extend(d);
            } else {
                uses.extend(self.uses_of(right));
                defs.extend(self.walrus_defs_of(right));
            }
        }
        // `x = <literal|ident>` (incl. `x: T = e`): record the
        // summarized RHS for constant propagation — simple identifier
        // targets with a single resulting definition only.
        if !augmented && defs.len() == 1 {
            if let (Some(l), Some(r)) = (
                node.child_by_field_name("left"),
                node.child_by_field_name("right"),
            ) {
                if l.kind() == "identifier"
                    && !matches!(r.kind(), "assignment" | "augmented_assignment")
                {
                    defs[0].value = rhs_value(r, self.source);
                    defs[0].rhs_is_call = is_bare_call(r);
                }
            }
        }
        (uses, defs)
    }

    /// `if` / `elif` / `else`. Alternatives are siblings in the
    /// `alternative` field; each `elif_clause` shares the
    /// condition/consequence field names of `if_statement`.
    fn gen_if(&mut self, node: Node) {
        if self.current.is_none() {
            return;
        }
        let join = self.new_block();

        let mut alts: Vec<Node> = Vec::new();
        let mut cursor = node.walk();
        for alt in node.children_by_field_name("alternative", &mut cursor) {
            alts.push(alt);
        }

        let mut clause = node;
        let mut idx = 0usize;
        loop {
            let c = self.current.unwrap();
            self.emit_condition(clause);

            let then_b = self.new_block();

            let next_is_elif = idx < alts.len() && alts[idx].kind() == "elif_clause";
            let next_is_else = idx < alts.len() && alts[idx].kind() == "else_clause";
            let next_test = if next_is_elif || next_is_else {
                self.new_block()
            } else {
                join
            };
            self.cond_edges(
                c,
                clause.child_by_field_name("condition"),
                then_b,
                next_test,
            );

            self.current = Some(then_b);
            if let Some(cons) = clause.child_by_field_name("consequence") {
                self.gen_seq(cons);
            }
            if let Some(t) = self.current.take() {
                self.edge(t, join);
            }

            if next_is_elif {
                self.current = Some(next_test);
                clause = alts[idx];
                idx += 1;
            } else if next_is_else {
                self.current = Some(next_test);
                if let Some(body) = alts[idx].child_by_field_name("body") {
                    self.gen_seq(body);
                }
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
                break;
            } else {
                break;
            }
        }
        self.current = Some(join);
    }

    /// `while cond: body [else: ...]`. The `else` clause runs on
    /// normal (condition-false) exit; `break` skips it.
    fn gen_while(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let cond_b = self.new_block();
        self.edge(c, cond_b);
        self.current = Some(cond_b);
        self.emit_condition(node);

        let body_b = self.new_block();
        let done = self.new_block();
        let else_b = self.new_else_block(node);
        let normal_exit = else_b.unwrap_or(done);
        self.cond_edges(
            cond_b,
            node.child_by_field_name("condition"),
            body_b,
            normal_exit,
        );

        self.current = Some(body_b);
        if let Some(body) = node.child_by_field_name("body") {
            self.loop_stack.push(LoopCtx {
                break_target: done,
                continue_target: cond_b,
                finally_depth: self.finally_stack.len(),
            });
            self.gen_seq(body);
            self.loop_stack.pop();
        }
        if let Some(t) = self.current.take() {
            self.edge(t, cond_b); // back edge
        }

        // X10 while-style slice: `while var <cmp> end: ...;
        // var += k` records induction bounds (ascending and
        // descending) when the update is the region's single
        // definition positioned so no use observes the post-update
        // value.
        if let Some(cond) = node.child_by_field_name("condition") {
            if let Some(ind) = self.while_induction(cond, c, cond_b, body_b, done) {
                self.inductions.push(ind);
            }
        }

        self.gen_loop_else(node, else_b, done);
        self.current = Some(done);
    }

    /// X10 while-style slice: recognize `while var <cmp> end:` with
    /// a single constant-step update of `var` (`var += k`,
    /// `var = var + k` ascending; `var -= k`, `var = var - k`
    /// descending; `k` a positive integer constant) and record the
    /// induction bounds. Mirrors the Rust `while` producer — only
    /// `<`/`<=`/`>`/`>=` conditions with the variable on the left
    /// qualify. The update must be the region's *single* definition
    /// of `var`, live in a block whose only successor is the
    /// condition header, with no later use of `var` in that block —
    /// otherwise a use could observe the post-update value and the
    /// bound refinement would be unsound. `start` is the last
    /// pre-header definition of `var` when its value summarizes to
    /// an expression (`None` leaves that side open).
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
        // integer constant: `var = var + k` / `var += k` ascending,
        // `var = var - k` / `var -= k` descending (`var = k - var`
        // is not monotone). Compound arithmetic lowers to the same
        // `x <op> e` value shape via `assign_parts`.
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

    /// `for target in iter: body [else: ...]`, desugared like the Rust
    /// frontend: a header block evaluates the iterator once, the body
    /// block re-binds the target each iteration.
    fn gen_for(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let (iter_uses, iter_defs, iter_expr_uses) = match node.child_by_field_name("right") {
            Some(r) => {
                let u = self.uses_of(r);
                let d = self.walrus_defs_of(r);
                let e = self.expr_uses_of(r);
                (u, d, e)
            }
            None => (vec![], vec![], vec![]),
        };

        let header = self.new_block();
        let body_b = self.new_block();
        let next_b = self.new_block();
        let done = self.new_block();
        let else_b = self.new_else_block(node);
        let normal_exit = else_b.unwrap_or(done);
        self.edge(c, header);
        self.edge(header, body_b);
        self.edge(header, normal_exit); // zero iterations

        self.current = Some(header);
        self.emit(Statement {
            uses: iter_uses,
            expr_uses: iter_expr_uses,
            defs: iter_defs,

            ..Default::default()
        });

        self.current = Some(body_b);
        if let Some(left) = node.child_by_field_name("left") {
            let (uses, defs) = self.lhs_parts(left);
            let expr_uses = self.expr_uses_of(left);
            if !uses.is_empty()
                || !defs.is_empty()
                || !expr_uses.is_empty()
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
        if let Some(body) = node.child_by_field_name("body") {
            self.loop_stack.push(LoopCtx {
                break_target: done,
                continue_target: next_b,
                finally_depth: self.finally_stack.len(),
            });
            self.gen_seq(body);
            self.loop_stack.pop();
        }
        if let Some(t) = self.current.take() {
            self.edge(t, next_b);
        }
        self.edge(next_b, body_b);
        // The iterator may be exhausted after any iteration: the latch
        // also reaches the normal exit (running `else` when present),
        // so defs inside the body flow to post-loop code.
        self.edge(next_b, normal_exit);

        self.gen_loop_else(node, else_b, done);
        self.current = Some(done);
        if let Some(ind) = self.for_induction(node, header, body_b, next_b, done) {
            self.inductions.push(ind);
        }
    }

    /// Recognize `for var in range(...)` induction — Python's
    /// canonical counted loop. `range(stop)`, `range(start, stop)`,
    /// and `range(start, stop, step)` with `step` a nonzero integer
    /// constant record (negative steps mark the induction
    /// `descending`); every other iterable or arity stays
    /// unmodeled.
    fn for_induction(
        &self,
        node: Node,
        header: usize,
        body_b: usize,
        next_b: usize,
        done: usize,
    ) -> Option<LoopInduction> {
        let left = node.child_by_field_name("left")?;
        if left.kind() != "identifier" {
            return None;
        }
        let var = node_text(&left, self.source).to_string();
        let right = node.child_by_field_name("right")?;
        let (start, end, descending, step) = range_bounds(right, self.source)?;
        Some(LoopInduction {
            var,
            start,
            end,
            inclusive: false,
            descending,
            step: Some(step),
            pos: pos_of(&node),
            region: Some(LoopRegion {
                header,
                body: body_b,
                latch: next_b,
                exit: done,
            }),
        })
    }

    /// Emit the `else` clause of a loop into `else_b`, joining at
    /// `done`. `break` already targets `done`, skipping the else.
    fn gen_loop_else(&mut self, node: Node, else_b: Option<usize>, done: usize) {
        let Some(eb) = else_b else { return };
        self.current = Some(eb);
        if let Some(body) = node
            .children(&mut node.walk())
            .find(|c| c.kind() == "else_clause")
            .and_then(|e| e.child_by_field_name("body"))
        {
            self.gen_seq(body);
        }
        if let Some(t) = self.current.take() {
            self.edge(t, done);
        }
    }

    /// A fresh block for a loop's `else` clause, if one exists.
    fn new_else_block(&mut self, node: Node) -> Option<usize> {
        let has_else = node
            .children(&mut node.walk())
            .any(|c| c.kind() == "else_clause");
        has_else.then(|| self.new_block())
    }

    /// `try` / `except` / `else` / `finally`, approximated: the try body
    /// runs to a join; each handler is reachable from the try-body entry
    /// (exceptions may occur anywhere in the body); `else` runs on
    /// normal completion; `finally` statements are appended to the join
    /// so they execute on every modeled normal-completion path. Exits
    /// (`return`/`raise`/`break`/`continue`) inside the try suite run
    /// the `finally` body before leaving via [`Self::run_finally_exits`].
    fn gen_try(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        let mut handlers = Vec::new();
        let mut else_clause = None;
        let mut finally_clause = None;
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            match child.kind() {
                "except_clause" | "except_group_clause" => handlers.push(child),
                "else_clause" => else_clause = Some(child),
                "finally_clause" => finally_clause = Some(child),
                _ => {}
            }
        }

        let join = self.new_block();
        let body_b = self.new_block();
        self.edge(c, body_b);

        // While the try suite (body, handlers, else) is generated,
        // exits route through this `finally`. The clause's own body is
        // generated after the ctx is removed, so exits inside it see
        // only outer finallys.
        if let Some(f) = finally_clause {
            self.finally_stack.push((body_b, f.range()));
        }

        // An exception can be raised at any statement in the try
        // body, so handler entries are reachable from every block
        // created while the body is generated (block granularity).
        let body_block_start = self.blocks.len();
        self.current = Some(body_b);
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_seq(body);
        }
        let body_block_end = self.blocks.len();
        let body_exit = self.current.take();

        if handlers.is_empty() && else_clause.is_none() {
            // try/finally (or bare try): normal completion goes to join.
            if let Some(t) = body_exit {
                self.edge(t, join);
            }
        } else {
            for h in &handlers {
                let hb = self.new_block();
                // Exception may occur anywhere in the try body, so
                // every body block reaches the handler — all of
                // these are error-flow edges (X9).
                self.edge_error(body_b, hb);
                for b in body_block_start..body_block_end {
                    self.edge_error(b, hb);
                }
                self.current = Some(hb);
                self.gen_handler(*h);
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
            }
            match (body_exit, else_clause) {
                (Some(t), Some(e)) => {
                    let eb = self.new_block();
                    self.edge(t, eb);
                    self.current = Some(eb);
                    if let Some(body) = e.child_by_field_name("body") {
                        self.gen_seq(body);
                    }
                    if let Some(x) = self.current.take() {
                        self.edge(x, join);
                    }
                }
                (Some(t), None) => self.edge(t, join),
                (None, Some(e)) => {
                    // Try body cannot complete normally; `else` is
                    // unreachable — model it anyway for completeness.
                    let eb = self.new_block();
                    self.edge(body_b, eb);
                    self.current = Some(eb);
                    if let Some(body) = e.child_by_field_name("body") {
                        self.gen_seq(body);
                    }
                    if let Some(x) = self.current.take() {
                        self.edge(x, join);
                    }
                }
                (None, None) => {}
            }
        }

        // Remove this try's ctx by tag: exiting paths may already have
        // consumed it via `run_finally_exits`.
        if let Some(i) = self
            .finally_stack
            .iter()
            .rposition(|(tag, _)| *tag == body_b)
        {
            self.finally_stack.remove(i);
        }

        // `finally` runs on every modeled normal-completion path:
        // emit its statements into the join block itself.
        if let Some(f) = finally_clause {
            self.current = Some(join);
            if let Some(body) = f.children(&mut f.walk()).find(|c| c.kind() == "block") {
                self.gen_seq(body);
            }
        }
        self.current = Some(join);
    }

    /// Run enclosing `finally` bodies for an exiting path
    /// (`return`/`raise`/`break`/`continue`), innermost first, popping
    /// ctxs down to `keep` (`0` for function-level exits, the loop's
    /// `finally_depth` for `break`/`continue`). Each clause is popped
    /// before its body is generated so exits inside it see only outer
    /// finallys; if the path dies inside a finally (e.g. a `return`
    /// there), remaining ctxs stay for the surviving path.
    fn run_finally_exits(&mut self, keep: usize) {
        while self.finally_stack.len() > keep && self.current.is_some() {
            let (_, range) = self.finally_stack.pop().expect("len checked");
            if let Some(f) = self
                .tree
                .root_node()
                .descendant_for_byte_range(range.start_byte, range.end_byte)
            {
                if let Some(body) = f.children(&mut f.walk()).find(|c| c.kind() == "block") {
                    self.gen_seq(body);
                }
            }
        }
    }

    /// One `except`/`except*` handler: exception-type uses, optional
    /// `as` binding, then the handler body.
    fn gen_handler(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();

        if node.kind() == "except_clause" {
            if let Some(value) = node.child_by_field_name("value") {
                uses.extend(self.uses_of(value));
                expr_uses.extend(self.expr_uses_of(value));
                defs.extend(self.walrus_defs_of(value));
                if value.kind() == "as_pattern" {
                    // `except E as e`: the alias binds inside an
                    // `as_pattern` expression.
                    let mut vc = value.walk();
                    for part in value.named_children(&mut vc) {
                        if part.kind() == "as_pattern_target" {
                            let (u, d) = self.lhs_parts(part);
                            uses.extend(u);
                            defs.extend(d);
                        }
                    }
                }
            }
            if let Some(alias) = node.child_by_field_name("alias") {
                if matches!(alias.kind(), "identifier" | "keyword_identifier") {
                    defs.push(self.def(node_text(&alias, self.source), pos_of(&alias)));
                } else {
                    uses.extend(self.uses_of(alias));
                    expr_uses.extend(self.expr_uses_of(alias));
                }
            }
        } else {
            // except_group_clause has no fields: every non-block named
            // child is an exception-type expression.
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() != "block" {
                    uses.extend(self.uses_of(child));
                    expr_uses.extend(self.expr_uses_of(child));
                    defs.extend(self.walrus_defs_of(child));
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
        if let Some(body) = node
            .children(&mut node.walk())
            .find(|c| c.kind() == "block")
        {
            self.gen_seq(body);
        }
    }

    /// `with item [as target], ...: body`. Context-manager values are
    /// uses; `as` aliases are definitions.
    fn gen_with(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut expr_uses = Vec::new();
        let mut defs = Vec::new();
        if let Some(with_clause) = node
            .children(&mut node.walk())
            .find(|c| c.kind() == "with_clause")
        {
            let mut cursor = with_clause.walk();
            for item in with_clause.named_children(&mut cursor) {
                if item.kind() != "with_item" {
                    continue;
                }
                if let Some(value) = item.child_by_field_name("value") {
                    uses.extend(self.uses_of(value));
                    expr_uses.extend(self.expr_uses_of(value));
                    defs.extend(self.walrus_defs_of(value));
                    if value.kind() == "as_pattern" {
                        // `cm() as f`: the alias target binds a name.
                        let mut vc = value.walk();
                        for part in value.named_children(&mut vc) {
                            if part.kind() == "as_pattern_target" {
                                let (u, d) = self.lhs_parts(part);
                                uses.extend(u);
                                defs.extend(d);
                            }
                        }
                    }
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
        if let Some(body) = node.child_by_field_name("body") {
            self.gen_seq(body);
        }
    }

    /// Uses evaluated in the enclosing scope when a `def` executes:
    /// parameter defaults and parameter/return annotations. The
    /// function name and parameter names are bindings, not uses.
    fn function_def_uses(&mut self, func: Node) -> Vec<VariableUse> {
        let mut uses = Vec::new();
        if let Some(params) = func.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for param in params.named_children(&mut cursor) {
                uses.extend(self.param_parts(param).0);
            }
        }
        if let Some(ret) = func.child_by_field_name("return_type") {
            uses.extend(self.uses_of(ret));
        }
        // Free variables of the body are uses of the enclosing scope
        // (closure captures); default/annotation uses above may
        // coincide with capture positions, so dedup by position.
        uses.extend(def_capture_uses(func, self.source, self.tree));
        let mut seen = std::collections::HashSet::new();
        uses.retain(|u| seen.insert((u.variable.clone(), u.pos.row, u.pos.col)));
        uses
    }

    /// A `def` statement: the name binds the function object in this
    /// scope; defaults and annotations evaluate at definition time.
    /// The body stays unanalyzed — each `def` still gets its own
    /// graph via [`function_graphs`].
    fn gen_function_stmt(&mut self, func: Node) {
        let uses = self.function_def_uses(func);
        // Defaults and annotations evaluate at definition time, so
        // compound expressions inside them are use-site reads too.
        let mut expr_uses = Vec::new();
        if let Some(params) = func.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for param in params.named_children(&mut cursor) {
                expr_uses.extend(self.expr_uses_of(param));
            }
        }
        if let Some(ret) = func.child_by_field_name("return_type") {
            expr_uses.extend(self.expr_uses_of(ret));
        }
        let mut defs = Vec::new();
        if let Some(name) = func.child_by_field_name("name") {
            if matches!(name.kind(), "identifier" | "keyword_identifier") {
                defs.push(self.def(node_text(&name, self.source), pos_of(&name)));
            }
        }
        self.emit(Statement {
            uses,
            expr_uses,
            defs,

            ..Default::default()
        });
    }

    /// Decorator expressions on a `decorated_definition` evaluate at
    /// definition time in the enclosing scope.
    fn decorator_uses(&mut self, node: Node) -> Vec<VariableUse> {
        let mut uses = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "decorator" {
                if let Some(expr) = child.named_children(&mut child.walk()).next() {
                    uses.extend(self.uses_of(expr));
                }
            }
        }
        uses
    }

    /// Compound expressions inside decorator expressions.
    fn decorator_expr_uses(&self, node: Node) -> Vec<ExprUse> {
        let mut out = Vec::new();
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "decorator" {
                if let Some(expr) = child.named_children(&mut child.walk()).next() {
                    out.extend(self.expr_uses_of(expr));
                }
            }
        }
        out
    }

    /// `class Name(bases, metaclass=...): body`. The class name binds
    /// in the enclosing scope; the header arguments (base classes,
    /// `metaclass=`, etc.) and each top-level class-body statement
    /// evaluate in the enclosing scope at class-creation time, so
    /// their identifiers are uses. Bindings inside the body become
    /// class attributes, not local definitions; nested `def`/`lambda`
    /// interiors stay unanalyzed (methods still get their own graphs).
    fn gen_class(&mut self, node: Node) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        if let Some(name) = node.child_by_field_name("name") {
            if matches!(name.kind(), "identifier" | "keyword_identifier") {
                defs.push(self.def(node_text(&name, self.source), pos_of(&name)));
            }
        }
        let mut expr_uses = Vec::new();
        if let Some(args) = node.child_by_field_name("superclasses") {
            uses.extend(self.uses_of(args));
            expr_uses.extend(self.expr_uses_of(args));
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
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for stmt in body.named_children(&mut cursor) {
                let uses = self.class_stmt_uses(stmt);
                let expr_uses = self.expr_uses_of(stmt);
                if !uses.is_empty() || !expr_uses.is_empty() || !self.pending_calls.is_empty() {
                    self.emit(Statement {
                        uses,
                        expr_uses,
                        defs: vec![],

                        ..Default::default()
                    });
                }
            }
        }
    }

    /// Uses contributed by one top-level class-body statement. Simple
    /// assignments contribute only their RHS/place uses (targets bind
    /// class attributes); `def`/`import` bind class attributes and
    /// contribute no uses; decorated defs contribute decorator uses;
    /// nested classes recurse. Other statements fall back to
    /// syntactic uses, which may over-count binding positions.
    fn class_stmt_uses(&mut self, stmt: Node) -> Vec<VariableUse> {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return Vec::new();
        }
        match stmt.kind() {
            "expression_statement" => {
                let mut cursor = stmt.walk();
                let first = stmt.named_children(&mut cursor).next();
                match first {
                    Some(f) if matches!(f.kind(), "assignment" | "augmented_assignment") => {
                        self.assign_parts(f).0
                    }
                    _ => self.uses_of(stmt),
                }
            }
            "assignment" | "augmented_assignment" => self.assign_parts(stmt).0,
            "type_alias_statement" => stmt
                .child_by_field_name("right")
                .map(|r| self.uses_of(r))
                .unwrap_or_default(),
            "decorated_definition" => {
                let mut uses = self.decorator_uses(stmt);
                let mut cursor = stmt.walk();
                for child in stmt.named_children(&mut cursor) {
                    match child.kind() {
                        "function_definition" => uses.extend(self.function_def_uses(child)),
                        "class_definition" => uses.extend(self.class_stmt_uses(child)),
                        _ => {}
                    }
                }
                uses
            }
            "function_definition" => self.function_def_uses(stmt),
            "class_definition" => {
                let mut uses = Vec::new();
                if let Some(args) = stmt.child_by_field_name("superclasses") {
                    uses.extend(self.uses_of(args));
                }
                if let Some(body) = stmt.child_by_field_name("body") {
                    let mut cursor = body.walk();
                    for s in body.named_children(&mut cursor) {
                        uses.extend(self.class_stmt_uses(s));
                    }
                }
                uses
            }
            "import_statement" | "import_from_statement" => Vec::new(),
            _ => self.uses_of(stmt),
        }
    }

    /// `match subject: case ...`. Subject uses fan out to each case
    /// body plus a no-match edge to the join. Case patterns bind
    /// capture names (see [`Self::case_pattern_parts`]); match success
    /// itself is not evaluated.
    fn gen_match(&mut self, node: Node) {
        let Some(c) = self.current else { return };

        if let Some(subject) = node.child_by_field_name("subject") {
            let uses = self.uses_of(subject);
            let expr_uses = self.expr_uses_of(subject);
            let defs = self.walrus_defs_of(subject);
            self.emit(Statement {
                uses,
                expr_uses,
                defs,

                ..Default::default()
            });
        }

        let join = self.new_block();
        self.edge(c, join); // no case matched

        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for case in body.named_children(&mut cursor) {
                if case.kind() != "case_clause" {
                    continue;
                }
                let cb = self.new_block();
                self.edge(c, cb);

                self.current = Some(cb);
                // Pattern bindings (and value-pattern uses) are
                // visible to the guard and the case body.
                let mut p_uses = Vec::new();
                let mut p_defs = Vec::new();
                let mut pc = case.walk();
                if let Some(pat) = case
                    .named_children(&mut pc)
                    .find(|c| c.kind() == "case_pattern")
                {
                    self.case_pattern_parts(pat, &mut p_uses, &mut p_defs);
                }
                if !p_uses.is_empty() || !p_defs.is_empty() {
                    self.emit(Statement {
                        uses: p_uses,
                        defs: p_defs,

                        expr_uses: Vec::new(),

                        ..Default::default()
                    });
                }
                if let Some(guard) = case.child_by_field_name("guard") {
                    // `if_clause` wraps the guard expression.
                    self.emit_expr_stmt(guard);
                }
                if let Some(cons) = case.child_by_field_name("consequence") {
                    self.gen_seq(cons);
                }
                if let Some(t) = self.current.take() {
                    self.edge(t, join);
                }
            }
        }
        self.current = Some(join);
    }

    /// Collect uses and binding definitions from a `case` pattern
    /// subtree. Capture names bind: `dotted_name` with a single
    /// identifier, `splat_pattern` (`*rest`/`**rest`), `as_pattern`
    /// aliases, and bare `identifier`s. Dotted value patterns
    /// (`Color.RED`, `mod.CONST`) contribute a use of their root
    /// object; literals and `_` bind nothing. `keyword_pattern`'s
    /// first child (the attribute name) and `class_pattern`'s first
    /// child (the class expression) are not bindings; `dict_pattern`
    /// keys are value patterns (uses only).
    fn case_pattern_parts(
        &mut self,
        node: Node,
        uses: &mut Vec<VariableUse>,
        defs: &mut Vec<Definition>,
    ) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "dotted_name" => {
                let mut cursor = node.walk();
                let idents: Vec<Node> = node
                    .named_children(&mut cursor)
                    .filter(|c| c.kind() == "identifier")
                    .collect();
                match idents.as_slice() {
                    // Bare name: capture pattern — binds.
                    [only] => {
                        defs.push(self.def(node_text(only, self.source), pos_of(only)));
                    }
                    // Dotted path: value pattern — the root object is
                    // evaluated; attribute segments are not variables.
                    [first, ..] => uses.push(VariableUse {
                        variable: node_text(first, self.source).to_string(),
                        pos: pos_of(first),
                    }),
                    [] => {}
                }
            }
            "keyword_pattern" => {
                // First named child is the attribute name (not a
                // binding); the rest are value patterns.
                let mut cursor = node.walk();
                for (i, child) in node.named_children(&mut cursor).enumerate() {
                    if i == 0 && child.kind() == "identifier" {
                        continue;
                    }
                    self.case_pattern_parts(child, uses, defs);
                }
            }
            "class_pattern" => {
                // First named child is the class expression — a use,
                // never a binding; remaining children are sub-patterns.
                let mut cursor = node.walk();
                for (i, child) in node.named_children(&mut cursor).enumerate() {
                    if i == 0 {
                        self.pattern_value_uses(child, uses);
                    } else {
                        self.case_pattern_parts(child, uses, defs);
                    }
                }
            }
            "dict_pattern" => {
                // Mapping keys are value patterns (uses only);
                // values and `**rest` are ordinary sub-patterns.
                let mut cursor = node.walk();
                for key in node.children_by_field_name("key", &mut cursor) {
                    self.pattern_value_uses(key, uses);
                }
                let mut cursor = node.walk();
                for val in node.children_by_field_name("value", &mut cursor) {
                    self.case_pattern_parts(val, uses, defs);
                }
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "splat_pattern" {
                        self.case_pattern_parts(child, uses, defs);
                    }
                }
            }
            "identifier" => {
                defs.push(self.def(node_text(&node, self.source), pos_of(&node)));
            }
            // `splat_pattern`, `as_pattern_target`, `case_pattern`,
            // `list_pattern`, `tuple_pattern`, `union_pattern`,
            // `as_pattern`, `pattern`, `pattern_list`, and literals:
            // recurse (literals contribute nothing).
            _ => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    self.case_pattern_parts(child, uses, defs);
                }
            }
        }
    }

    /// Uses contributed by a value pattern (a `class_pattern`'s class
    /// expression or a `dict_pattern` key): dotted paths evaluate
    /// their root object; literals contribute nothing.
    fn pattern_value_uses(&self, node: Node, uses: &mut Vec<VariableUse>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        if node.kind() == "dotted_name" {
            let mut cursor = node.walk();
            if let Some(first) = node
                .named_children(&mut cursor)
                .find(|c| c.kind() == "identifier")
            {
                uses.push(VariableUse {
                    variable: node_text(&first, self.source).to_string(),
                    pos: pos_of(&first),
                });
            }
            return;
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.pattern_value_uses(child, uses);
        }
    }

    /// `return [expr]`: emits the operand's uses plus a
    /// [`ReturnValue`] marker for interprocedural summaries — a bare
    /// `return` is a unit exit, an unsummarizable operand a value
    /// exit. The path dies after (enclosing `finally`s run via the
    /// caller).
    fn gen_return(&mut self, node: Node) {
        // `return a, b` yields a tuple — only a single operand
        // summarizes; multiple operands stay unsummarized.
        let operands: Vec<Node> = node.named_children(&mut node.walk()).collect();
        let value = match operands.as_slice() {
            [] => None,
            [single] => Some(*single),
            _ => None,
        };
        let has_value = !operands.is_empty();
        let rv = ReturnValue {
            expr: value.and_then(|v| expr_summary(v, self.source)),
            unit: !has_value,
            pos: pos_of(&node),
        };
        let uses = self.uses_of(node);
        let expr_uses = self.expr_uses_of(node);
        let defs = self.walrus_defs_of(node);
        self.emit(Statement {
            uses,
            expr_uses,
            defs,
            returns: vec![rv],

            ..Default::default()
        });
    }

    /// `break` / `continue`: edge to the nearest loop's target, then
    /// the fallthrough path dies. `finally` bodies enclosing the jump
    /// but inside the target loop run first.
    fn gen_jump(&mut self, node: Node) {
        self.emit_expr_stmt(node);
        if self.current.is_some() {
            let is_break = node.kind() == "break_statement";
            let target = if is_break {
                self.loop_stack.last().map(|l| l.break_target)
            } else {
                self.loop_stack.last().map(|l| l.continue_target)
            };
            let keep = self.loop_stack.last().map(|l| l.finally_depth).unwrap_or(0);
            self.run_finally_exits(keep);
            if let (Some(last), Some(t)) = (self.current.take(), target) {
                self.edge(last, t);
            }
        }
        self.current = None;
    }

    /// Emit uses (+ walrus defs) of an `if`/`while` condition
    /// expression into the current block.
    fn emit_condition(&mut self, node: Node) {
        let Some(cond) = node.child_by_field_name("condition") else {
            return;
        };
        let uses = self.uses_of(cond);
        let expr_uses = self.expr_uses_of(cond);
        let defs = self.walrus_defs_of(cond);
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

    /// Uses and definitions for one function parameter.
    fn param_parts(&mut self, param: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        match param.kind() {
            "identifier" | "keyword_identifier" => {
                defs.push(self.def(node_text(&param, self.source), pos_of(&param)));
            }
            "typed_parameter" => {
                let mut cursor = param.walk();
                for child in param.named_children(&mut cursor) {
                    match child.kind() {
                        "identifier" | "keyword_identifier" => {
                            defs.push(self.def(node_text(&child, self.source), pos_of(&child)));
                        }
                        "list_splat_pattern" | "dictionary_splat_pattern" => {
                            let (u, d) = self.lhs_parts(child);
                            uses.extend(u);
                            defs.extend(d);
                        }
                        _ => uses.extend(self.uses_of(child)),
                    }
                }
            }
            "default_parameter" | "typed_default_parameter" => {
                if let Some(name) = param.child_by_field_name("name") {
                    let (u, d) = self.lhs_parts(name);
                    uses.extend(u);
                    defs.extend(d);
                }
                if let Some(ty) = param.child_by_field_name("type") {
                    uses.extend(self.uses_of(ty));
                }
                if let Some(value) = param.child_by_field_name("value") {
                    uses.extend(self.uses_of(value));
                    defs.extend(self.walrus_defs_of(value));
                }
            }
            _ => {
                let (u, d) = self.lhs_parts(param);
                uses.extend(u);
                defs.extend(d);
            }
        }
        (uses, defs)
    }

    /// Definitions bound by an import statement: `import a.b` binds
    /// `a`, `import a.b as x` binds `x`, `from m import n [as m2]`
    /// binds `n`/`m2`. Star imports bind unknown names and produce no
    /// definitions. `from __future__ import ...` binds nothing.
    fn import_defs(&mut self, node: Node) -> Vec<Definition> {
        if node.kind() == "future_import_statement" {
            return Vec::new();
        }
        let from_import = node.kind() == "import_from_statement";
        let mut out = Vec::new();
        let mut cursor = node.walk();
        for name in node.children_by_field_name("name", &mut cursor) {
            if name.kind() == "aliased_import" {
                if let Some(alias) = name.child_by_field_name("alias") {
                    out.push(self.def(node_text(&alias, self.source), pos_of(&alias)));
                }
                continue;
            }
            // dotted_name: collect identifier segments in order.
            let mut segs = Vec::new();
            dotted_segments(name, self.source, &mut segs);
            let pick = if from_import {
                segs.last()
            } else {
                segs.first()
            };
            if let Some((text, pos)) = pick {
                out.push(self.def(text, *pos));
            }
        }
        out
    }

    /// Uses and definitions for an assignment target (`pattern` /
    /// `pattern_list`): identifiers bind, attribute/subscript targets
    /// evaluate their object and index as uses.
    fn lhs_parts(&mut self, node: Node) -> (Vec<VariableUse>, Vec<Definition>) {
        let mut uses = Vec::new();
        let mut defs = Vec::new();
        self.collect_lhs(node, &mut uses, &mut defs);
        (uses, defs)
    }

    fn collect_lhs(&mut self, node: Node, uses: &mut Vec<VariableUse>, defs: &mut Vec<Definition>) {
        let _depth = DepthGuard::enter();
        if !_depth.is_active() {
            return;
        }
        match node.kind() {
            "identifier" | "keyword_identifier" => {
                defs.push(self.def(node_text(&node, self.source), pos_of(&node)));
                return;
            }
            "attribute" | "subscript" => {
                uses.extend(self.uses_of(node));
                return;
            }
            "as_pattern_target"
            | "tuple_pattern"
            | "list_pattern"
            | "pattern_list"
            | "list_splat_pattern"
            | "dictionary_splat_pattern" => {}
            _ => {
                let mut cursor = node.walk();
                if node.named_child_count() == 0 {
                    return;
                }
                for child in node.named_children(&mut cursor) {
                    self.collect_lhs(child, uses, defs);
                }
                return;
            }
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self.collect_lhs(child, uses, defs);
        }
    }

    /// Walrus (`:=`) definitions in an expression subtree. Lambda and
    /// nested-scope interiors are skipped (their walruses are local).
    fn walrus_defs_of(&mut self, node: Node) -> Vec<Definition> {
        let mut raw = Vec::new();
        collect_walrus(node, self.source, &mut raw);
        raw.into_iter().map(|(v, p)| self.def(&v, p)).collect()
    }

    fn uses_of(&mut self, node: Node) -> Vec<VariableUse> {
        let mut out = Vec::new();
        collect_uses(node, self.source, self.tree, &mut out);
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

/// Collect compound-expression uses from an expression subtree.
/// Every `unary_operator`/`binary_operator`/`comparison_operator`/
/// `boolean_operator` node that [`rhs_value`] summarizes to a
/// [`DefValue::Expr`] tree is recorded at its own position; children
/// are still visited so nested subexpressions each get their own
/// use. Traversal scope rules mirror [`collect_uses`]: comprehension
/// targets and nested function/class/lambda interiors are skipped.
fn collect_expr_uses(node: Node, source: &str, out: &mut Vec<ExprUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "unary_operator" | "binary_operator" | "comparison_operator" | "boolean_operator" => {
            if let Some(DefValue::Expr(e @ (Expr::Unary { .. } | Expr::Binary { .. }))) =
                rhs_value(node, source)
            {
                out.push(ExprUse {
                    expr: e,
                    pos: pos_of(&node),
                });
            }
        }
        "for_in_clause" => {
            // Comprehension `for target in iter`: the target is
            // comprehension-local; the iterable and conditions are
            // evaluated.
            let left = node.child_by_field_name("left");
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if Some(child) != left {
                    collect_expr_uses(child, source, out);
                }
            }
            return;
        }
        "lambda"
        | "function_definition"
        | "class_definition"
        | "decorated_definition"
        | "comment" => return,
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_expr_uses(child, source, out);
    }
}

/// Collect `(name, pos)` of identifier segments of a dotted import name.
fn dotted_segments(node: Node, source: &str, out: &mut Vec<(String, SourcePos)>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    if node.kind() == "identifier" {
        out.push((node_text(&node, source).to_string(), pos_of(&node)));
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        dotted_segments(child, source, out);
    }
}

/// Collect `:=` target `(name, pos)` pairs, skipping lambda and
/// nested-scope interiors.
fn collect_walrus(node: Node, source: &str, out: &mut Vec<(String, SourcePos)>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "named_expression" => {
            if let Some(name) = node.child_by_field_name("name") {
                out.push((node_text(&name, source).to_string(), pos_of(&name)));
            }
            if let Some(value) = node.child_by_field_name("value") {
                collect_walrus(value, source, out);
            }
            return;
        }
        "lambda" | "function_definition" | "class_definition" | "decorated_definition" => {
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_walrus(child, source, out);
    }
}

/// Collect variable-use positions from an expression subtree.
///
/// Counts `identifier`/`keyword_identifier` nodes, excluding attribute
/// names, keyword-argument names, walrus targets, `as` aliases,
/// comprehension loop targets, dotted-name tail segments, and the
/// interiors of nested defs/classes. Lambda interiors contribute
/// their free variables as capture uses via
/// [`lambda_capture_uses`].
fn collect_uses(node: Node, source: &str, tree: &Tree, out: &mut Vec<VariableUse>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "identifier" | "keyword_identifier" => {
            out.push(VariableUse {
                variable: node_text(&node, source).to_string(),
                pos: pos_of(&node),
            });
            return;
        }
        "attribute" => {
            // `a.b`: only the object is a use; `b` is a field name.
            if let Some(obj) = node.child_by_field_name("object") {
                collect_uses(obj, source, tree, out);
            }
            return;
        }
        "named_expression" => {
            // `x := e`: the target is a definition, not a use.
            if let Some(value) = node.child_by_field_name("value") {
                collect_uses(value, source, tree, out);
            }
            return;
        }
        "as_pattern_target" => return,
        "for_in_clause" => {
            // Comprehension `for target in iter`: the target is
            // comprehension-local; the iterable and conditions are uses.
            let left = node.child_by_field_name("left");
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if Some(child) == left {
                    continue;
                }
                collect_uses(child, source, tree, out);
            }
            return;
        }
        "keyword_argument" => {
            if let Some(value) = node.child_by_field_name("value") {
                collect_uses(value, source, tree, out);
            }
            return;
        }
        "dotted_name" => {
            // `a.b.c` in type/import-ish positions: only the root is a
            // plausible variable use.
            let mut cursor = node.walk();
            if let Some(first) = node.named_children(&mut cursor).next() {
                collect_uses(first, source, tree, out);
            }
            return;
        }
        "lambda" => {
            out.extend(lambda_capture_uses(node, source, tree));
            return;
        }
        "function_definition" => {
            out.extend(def_capture_uses(node, source, tree));
            return;
        }
        "class_definition" | "comment" => return,
        // `decorated_definition` recurses: decorator expressions are
        // definition-time uses and the inner `def` contributes its
        // capture uses.
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_uses(child, source, tree, out);
    }
}

/// Variables a `lambda` body reads from the enclosing scope: uses in
/// the lambda's own graph with no reaching definition inside it
/// (parameters and walrus targets are local to the lambda). Mirrors
/// the Rust closure-capture rule in `rust::cfg`.
fn lambda_capture_uses(lambda: Node, source: &str, tree: &Tree) -> Vec<VariableUse> {
    let graph = build_lambda(source, lambda, tree);
    graph_capture_uses(&graph)
}

/// Variables a nested `def` reads from enclosing scopes: uses in the
/// def's own graph with no reaching definition inside it (parameters,
/// locals, and walrus targets are local to the def). Mirrors
/// [`lambda_capture_uses`]; nested defs/lambdas propagate their own
/// captures upward through the same path.
fn def_capture_uses(func: Node, source: &str, tree: &Tree) -> Vec<VariableUse> {
    let graph = build_function(source, func, tree);
    graph_capture_uses(&graph)
}

/// Uses in `graph` that no definition inside it reaches — the free
/// variables a deferred context captures from its enclosing scope.
fn graph_capture_uses(graph: &FunctionGraph) -> Vec<VariableUse> {
    let mut seen = std::collections::HashSet::new();
    reaching_definitions(graph)
        .into_iter()
        .filter(|r| r.reaching.is_empty())
        .filter(|r| seen.insert(r.variable.clone()))
        .map(|r| VariableUse {
            variable: r.variable,
            pos: r.use_pos,
        })
        .collect()
}

/// Summarize an assignment right-hand side for constant propagation:
/// literals become [`DefValue::Const`], bare identifiers become
/// [`DefValue::Var`] copies, parenthesized expressions unwrap, unary
/// `-`/`+` on integer literals negates; everything else (calls,
/// arithmetic, floats, `None`, f-strings) is `None`.
/// `true` when `node` is exactly one call — the `x = f()` shape.
/// Parentheses unwrap; `await f()`, `-f()`, `f().attr`, subscripts,
/// and every other wrapper stay `false`. Feeds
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
        "call" => true,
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
        "integer" => py_int(node_text(&node, source)).map(|i| DefValue::Const(ConstValue::Int(i))),
        "string" => {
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
        "none" => Some(DefValue::Const(ConstValue::Null)),
        "identifier" | "keyword_identifier" => {
            Some(DefValue::Var(node_text(&node, source).to_string()))
        }
        "unary_operator" | "not_operator" => unary_def_value(node, source),
        "binary_operator" | "comparison_operator" | "boolean_operator" => {
            binary_def_value(node, source)
        }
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

/// Map an augmented-assignment operator token (`+=`, `-=`, ...) to
/// the [`BinOp`] spelling of `x <op> e`; operators without an `Expr`
/// spelling (`//=`, `**=`, bitwise, shifts) return `None`.
fn aug_assign_op(text: &str) -> Option<BinOp> {
    Some(match text {
        "+=" => BinOp::Add,
        "-=" => BinOp::Sub,
        "*=" => BinOp::Mul,
        "/=" => BinOp::Div,
        "%=" => BinOp::Rem,
        _ => return None,
    })
}

/// Map an operator token to a [`BinOp`]; unsupported operators
/// (bitwise, shifts, `in`, `is`, `instanceof`, ...) return `None`.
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

/// Summarize an expression for call arguments and return operands:
/// the [`rhs_value`] leaf summary converted to an [`Expr`] tree;
/// `None` for unsummarizable expressions.
fn expr_summary(node: Node, source: &str) -> Option<Expr> {
    rhs_value(node, source).map(def_to_expr)
}

/// `(start, end, descending)` bound summaries for a `range(...)`
/// call iterable — `None` when `node` is not a bare `range` call
/// with 1–3 positional arguments and a nonzero constant step.
/// `range(stop)` yields start 0; a three-argument form requires its
/// step to summarize to a nonzero integer constant — positive steps
/// ascend (`i < stop`), negative steps descend (`i > stop`, recorded
/// via `descending`). Splat arguments are rejected: `range(*xs)`
/// arity is unknowable.
fn range_bounds(node: Node, source: &str) -> Option<(Option<Expr>, Option<Expr>, bool, i64)> {
    if node.kind() != "call" {
        return None;
    }
    let func = node.child_by_field_name("function")?;
    if func.kind() != "identifier" || node_text(&func, source) != "range" {
        return None;
    }
    let args_node = node.child_by_field_name("arguments")?;
    let mut cursor = args_node.walk();
    let mut args = Vec::new();
    for c in args_node.named_children(&mut cursor) {
        match c.kind() {
            "keyword_argument" | "list_splat" | "dictionary_splat" => return None,
            _ => args.push(c),
        }
    }
    let (start, end) = match args.as_slice() {
        [stop] => (
            Some(Expr::Const(ConstValue::Int(0))),
            expr_summary(*stop, source),
        ),
        [start, end] | [start, end, _] => {
            (expr_summary(*start, source), expr_summary(*end, source))
        }
        _ => return None,
    };
    let mut descending = false;
    let mut step = 1i64;
    if let [_, _, step_node] = args.as_slice() {
        match expr_summary(*step_node, source) {
            Some(Expr::Const(ConstValue::Int(k))) if k > 0 => step = k,
            Some(Expr::Const(ConstValue::Int(k))) if k < 0 => {
                descending = true;
                step = k.checked_abs()?;
            }
            _ => return None,
        }
    }
    Some((start, end, descending, step))
}

/// The bound name of one `parameters` child for
/// [`FunctionGraph::params`]: plain/typed/defaulted identifiers and
/// `*args`/`**kwargs` splats; `None` for separators and anything
/// unrecognized (the caller records a `<paramN>` placeholder).
fn param_name(param: Node, source: &str) -> Option<String> {
    match param.kind() {
        "identifier" | "keyword_identifier" => Some(node_text(&param, source).to_string()),
        "typed_parameter" | "default_parameter" | "typed_default_parameter" => {
            if let Some(name) = param.child_by_field_name("name") {
                return Some(node_text(&name, source).to_string());
            }
            param
                .named_children(&mut param.walk())
                .find(|c| matches!(c.kind(), "identifier" | "keyword_identifier"))
                .map(|c| node_text(&c, source).to_string())
        }
        "list_splat_pattern" | "dictionary_splat_pattern" => param
            .named_children(&mut param.walk())
            .find(|c| c.kind() == "identifier")
            .map(|c| node_text(&c, source).to_string()),
        _ => None,
    }
}

/// The `::`-joined names of enclosing `class`/`def` scopes for a
/// `function_definition` — the `container` half of the entity suffix
/// used by `FunctionCalls`/`Symbol::container` (e.g. `A::method`
/// scopes produce `A::method::inner` entities).
fn scope_qualifier(func: Node, source: &str) -> Option<String> {
    let mut scopes = Vec::new();
    let mut cur = func.parent();
    while let Some(n) = cur {
        match n.kind() {
            "function_definition" | "class_definition" => {
                if let Some(name) = n.child_by_field_name("name") {
                    scopes.push(node_text(&name, source).to_string());
                }
            }
            "module" => break,
            _ => {}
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

/// Build a [`CallRecord`] for a `call` node. An `attribute` callee
/// (`obj.m(...)`, `mod.f(...)`) is a method call whose receiver is
/// summarized separately; every other callee form is a path call.
/// Arguments keep positional alignment: the first keyword or splat
/// argument truncates the list — arguments after it cannot be
/// aligned reliably and would over-claim constants.
fn call_record(node: Node, source: &str) -> Option<CallRecord> {
    let func = node.child_by_field_name("function")?;
    let method = func.kind() == "attribute";
    let receiver = if method {
        func.child_by_field_name("object")
            .and_then(|o| expr_summary(o, source))
    } else {
        None
    };
    let mut args = Vec::new();
    if let Some(arglist) = node.child_by_field_name("arguments") {
        for arg in arglist.named_children(&mut arglist.walk()) {
            match arg.kind() {
                "keyword_argument" | "list_splat" | "dictionary_splat" => break,
                _ => args.push(expr_summary(arg, source)),
            }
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

/// Collect [`CallRecord`]s from an expression subtree: every `call`
/// node contributes one record and the walk descends into it so
/// nested calls (arguments, receivers) are recorded separately.
/// Lambda/def/class interiors are skipped — their calls belong to
/// their own graphs (class bodies contribute theirs via the
/// class-creation uses path).
fn collect_calls(node: Node, source: &str, out: &mut Vec<CallRecord>) {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return;
    }
    match node.kind() {
        "call" => {
            if let Some(rec) = call_record(node, source) {
                out.push(rec);
            }
        }
        "lambda" | "function_definition" | "class_definition" => return,
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_calls(child, source, out);
    }
}

/// `-x`/`not x`/`+x` summaries: integer-literal negation stays a
/// [`DefValue::Const`] fast path; general operands become
/// [`DefValue::Expr`] trees evaluated during constant propagation.
fn unary_def_value(node: Node, source: &str) -> Option<DefValue> {
    let _depth = DepthGuard::enter();
    if !_depth.is_active() {
        return None;
    }
    // `not_operator` carries no operator token — the kind is the
    // operator; `unary_operator` exposes it as an anonymous child.
    let op_text = if node.kind() == "not_operator" {
        "not".to_string()
    } else {
        let op = node
            .child_by_field_name("operator")
            .or_else(|| node.children(&mut node.walk()).find(|c| !c.is_named()))?;
        node_text(&op, source).to_string()
    };
    let op_text = op_text.as_str();
    let arg = node
        .child_by_field_name("argument")
        .or_else(|| node.named_children(&mut node.walk()).next())?;
    if arg.kind() == "integer" && matches!(op_text, "-" | "+") {
        let sign: i64 = if op_text == "-" { -1 } else { 1 };
        return py_int(node_text(&arg, source)).map(|i| DefValue::Const(ConstValue::Int(sign * i)));
    }
    let unop = match op_text {
        "-" => UnOp::Neg,
        "not" => UnOp::Not,
        "+" => return rhs_value(arg, source),
        _ => return None,
    };
    Some(DefValue::Expr(Expr::Unary {
        op: unop,
        expr: Box::new(def_to_expr(rhs_value(arg, source)?)),
    }))
}

/// Parse a Python `integer` literal as `i64`: decimal/`0x`/`0b`/`0o`
/// radixes and `_` separators.
fn py_int(text: &str) -> Option<i64> {
    let t = text.replace('_', "");
    let (radix, digits) = if let Some(h) = t.strip_prefix("0x") {
        (16, h)
    } else if let Some(b) = t.strip_prefix("0b") {
        (2, b)
    } else if let Some(o) = t.strip_prefix("0o") {
        (8, o)
    } else {
        (10, t.as_str())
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

    fn fixture(rel: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/vertical-slice")
            .join(rel)
    }

    fn parse_str(src: &str) -> PythonFile {
        PythonFile::parse_str(PathBuf::from("t.py"), src.to_string())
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
    fn match_case_patterns_bind_captures() {
        let f = parse_str(
            r#"class Point: pass
class Color: pass
Color.RED = 1
def f(x):
    match x:
        case [a, *rest]:
            return a
        case Point(x=px, y=_):
            return px
        case {"k": v, **kw}:
            return v
        case Color.RED:
            return 0
        case 1 | "s" as name if name:
            return name
"#,
        );
        let g = function_graphs(&f).remove(0);
        let defs = all_defs(&g);
        for bound in ["a", "rest", "px", "v", "kw", "name"] {
            assert!(defs.contains(&bound), "missing def {bound}: {defs:?}");
        }
        // `_`, the `y` keyword name, and the `"k"` key bind nothing.
        assert!(!defs.contains(&"_"));
        assert!(!defs.contains(&"y"));
        assert!(!defs.contains(&"k"));
        let uses = all_uses(&g);
        // Class names and dotted value patterns are uses.
        assert!(uses.contains(&"Point"), "uses: {uses:?}");
        assert!(uses.contains(&"Color"), "uses: {uses:?}");
        // The `as name` binding reaches the `if name` guard.
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(&g);
        let name_uses: Vec<_> = results.iter().filter(|r| r.variable == "name").collect();
        assert!(name_uses.iter().all(|u| !u.reaching.is_empty()));
    }

    #[test]
    fn extracts_graph_for_fixture_main() {
        let f = PythonFile::parse(&fixture("scripts/report.py")).unwrap();
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 1);
        let g = &graphs[0];
        assert_eq!(g.name, "main");
        for b in &g.blocks {
            for &s in &b.successors {
                assert!(s < g.blocks.len());
            }
        }
    }

    #[test]
    fn decorator_expressions_contribute_uses() {
        let f = parse_str(
            "def dec(fn):\n    return fn\n\nclass C:\n    pass\n\ndef f():\n    @dec\n    @C.attr(1)\n    def inner():\n        pass\n    return inner\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let uses = all_uses(g);
        assert!(uses.contains(&"dec"), "uses: {uses:?}");
        assert!(uses.contains(&"C"), "uses: {uses:?}");
        // The decorated `def inner` binds its name like an
        // undecorated `def`; its body stays unanalyzed (`pass`
        // contributes nothing).
        assert!(all_defs(g).contains(&"inner"));
    }

    #[test]
    fn def_statement_binds_name_and_def_time_uses() {
        let f = parse_str(
            "def default():\n    return 1\n\ndef f():\n    def inner(x=default(), y: int = 2) -> default:\n        pass\n    return inner\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"inner"), "defs: {defs:?}");
        // Parameter names bind inside `inner`, not the enclosing
        // scope; defaults and annotations are def-time uses.
        assert!(!defs.contains(&"x") && !defs.contains(&"y"));
        let uses = all_uses(g);
        assert!(uses.contains(&"default"), "uses: {uses:?}");
        assert!(uses.contains(&"int"), "uses: {uses:?}");
        // `return inner` reaches the `def` binding.
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(g);
        let inner_uses: Vec<_> = results.iter().filter(|r| r.variable == "inner").collect();
        assert!(inner_uses.iter().any(|u| !u.reaching.is_empty()));
    }

    #[test]
    fn decorated_class_binds_name_and_header_uses() {
        let f = parse_str(
            "def dec(c):\n    return c\n\ndef f():\n    @dec\n    class C(Base, metaclass=Meta):\n        x = 1\n    return C\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        assert!(defs.contains(&"C"), "defs: {defs:?}");
        let uses = all_uses(g);
        assert!(
            uses.contains(&"dec") && uses.contains(&"Base") && uses.contains(&"Meta"),
            "uses: {uses:?}"
        );
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(g);
        let c_uses: Vec<_> = results.iter().filter(|r| r.variable == "C").collect();
        assert!(c_uses.iter().any(|u| !u.reaching.is_empty()));
    }

    #[test]
    fn type_alias_rhs_contributes_uses_without_def() {
        let f = parse_str("def f():\n    type X = list[int]\n    x: X = []\n    return x\n");
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        assert!(uses.contains(&"list"), "uses: {uses:?}");
        // The alias name `X` binds no definition; the annotation use
        // of `X` still counts (annotations are uses).
        assert!(!all_defs(&g).contains(&"X"), "defs: {:?}", all_defs(&g));
        assert!(uses.contains(&"X"), "uses: {uses:?}");
    }

    #[test]
    fn params_become_entry_defs() {
        let f = parse_str("def add(a, b=1):\n    return a + b\n");
        let g = function_graphs(&f).remove(0);
        let entry = &g.blocks[g.entry];
        let def_names: Vec<&str> = entry
            .statements
            .iter()
            .flat_map(|s| s.defs.iter().map(|d| d.variable.as_str()))
            .collect();
        assert_eq!(def_names, vec!["a", "b"]);
        let uses = all_uses(&g);
        assert!(uses.contains(&"a"));
        assert!(uses.contains(&"b"));
    }

    #[test]
    fn default_param_sees_earlier_param() {
        let f = parse_str("def f(a, b=a):\n    return b\n");
        let g = function_graphs(&f).remove(0);
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(&g);
        // The `a` use in `b=a`'s default reaches the `a` parameter def.
        let a_uses: Vec<_> = results.iter().filter(|r| r.variable == "a").collect();
        assert!(a_uses.iter().any(|u| !u.reaching.is_empty()));
    }

    #[test]
    fn assignment_and_augmented_assignment() {
        let f = parse_str("def f():\n    x = 1\n    x += y\n    return x\n");
        let g = function_graphs(&f).remove(0);
        let defs = all_defs(&g);
        assert_eq!(defs.iter().filter(|d| **d == "x").count(), 2);
        // `x += y` uses x before redefining it.
        let stmt = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .find(|s| {
                s.defs.iter().any(|d| d.variable == "x") && s.uses.iter().any(|u| u.variable == "x")
            })
            .expect("augmented assignment statement");
        assert!(stmt.uses.iter().any(|u| u.variable == "y"));
    }

    #[test]
    fn attribute_and_subscript_targets_are_uses() {
        let f = parse_str("def f(d, k):\n    d[k] = 1\n    obj.field = 2\n    return d\n");
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        assert!(uses.contains(&"d"));
        assert!(uses.contains(&"k"));
        assert!(uses.contains(&"obj"));
        assert!(!uses.contains(&"field"));
    }

    #[test]
    fn if_else_branches_join() {
        let f = parse_str(
            "def f(x):\n    if x:\n        a = 1\n    else:\n        a = 2\n    return a\n",
        );
        let g = function_graphs(&f).remove(0);
        let a_defs = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "a")
            .count();
        assert_eq!(a_defs, 2);
        // return a reaches both definitions.
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(&g);
        let ret_use = results
            .iter()
            .find(|r| r.variable == "a")
            .expect("use of a in return");
        assert_eq!(ret_use.reaching.len(), 2);
    }

    #[test]
    fn elif_chain() {
        let f = parse_str(
            "def f(x):\n    if x == 1:\n        a = 1\n    elif x == 2:\n        a = 2\n    else:\n        a = 3\n    return a\n",
        );
        let g = function_graphs(&f).remove(0);
        let a_defs = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "a")
            .count();
        assert_eq!(a_defs, 3);
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(&g);
        let ret_use = results
            .iter()
            .find(|r| r.variable == "a")
            .expect("use of a in return");
        assert_eq!(ret_use.reaching.len(), 3);
    }

    #[test]
    fn for_loop_has_back_edge_and_target_def() {
        let f = parse_str("def f(xs):\n    for x in xs:\n        print(x)\n    return x\n");
        let g = function_graphs(&f).remove(0);
        let has_x_def = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .any(|d| d.variable == "x");
        assert!(has_x_def, "expected `x` target definition");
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

        let f = parse_str("def f(xs):\n    x = 0\n    for i in xs:\n        x = i\n    return x\n");
        let g = function_graphs(&f).remove(0);
        // The latch reaches the normal exit (iterator exhaustion), so
        // the in-loop `x = i` store is live for the post-loop `x` use.
        let dead = dead_stores(&g);
        assert!(
            !dead.iter().any(|d| d.variable == "x"),
            "unexpected dead stores: {dead:?}"
        );
    }

    #[test]
    fn import_defs_extracted() {
        let f = parse_str(
            "def f():\n    import os.path\n    import json as j\n    from a.b import c, d as e\n    return c\n",
        );
        let g = function_graphs(&f).remove(0);
        let defs = all_defs(&g);
        assert!(defs.contains(&"os")); // `import os.path` binds `os`
        assert!(defs.contains(&"j"));
        assert!(defs.contains(&"c"));
        assert!(defs.contains(&"e")); // `d as e` binds `e`, not `d`
        assert!(!defs.contains(&"d"));
        assert!(!defs.contains(&"a"));
        assert!(!defs.contains(&"b"));
    }

    #[test]
    fn walrus_defines_in_expression() {
        let f =
            parse_str("def f(xs):\n    if (n := len(xs)) > 0:\n        return n\n    return 0\n");
        let g = function_graphs(&f).remove(0);
        let n_defs = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "n")
            .count();
        assert_eq!(n_defs, 1, "walrus target should be defined once");
        // `n` in return reaches the walrus definition.
        use strata_core::dataflow::reaching_definitions;
        let results = reaching_definitions(&g);
        let n_use = results
            .iter()
            .find(|r| r.variable == "n")
            .expect("use of n");
        assert_eq!(n_use.reaching.len(), 1);
    }

    #[test]
    fn with_as_binds_target() {
        let f = parse_str("def f():\n    with open('x') as fh:\n        return fh.read()\n");
        let g = function_graphs(&f).remove(0);
        let defs = all_defs(&g);
        assert!(defs.contains(&"fh"));
        let uses = all_uses(&g);
        assert!(uses.contains(&"open"));
        assert!(uses.contains(&"fh"));
        assert!(!uses.contains(&"read")); // attribute name, not a use
    }

    #[test]
    fn try_except_models_handlers_as_branches() {
        let f = parse_str(
            "def f():\n    try:\n        x = risky()\n    except ValueError as e:\n        x = 0\n    finally:\n        cleanup()\n    return x\n",
        );
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        assert!(uses.contains(&"risky"));
        assert!(uses.contains(&"cleanup"));
        assert!(uses.contains(&"ValueError"));
        let defs = all_defs(&g);
        assert!(defs.contains(&"e")); // `except ... as e` binds e
        assert!(defs.contains(&"x"));
    }

    #[test]
    fn try_handlers_reachable_from_every_body_block() {
        use strata_core::dataflow::reaching_definitions;
        let f = parse_str(
            "def f(c):\n    try:\n        if c:\n            y = 2\n        risky()\n    except ValueError:\n        return y\n    return 0\n",
        );
        let g = function_graphs(&f).remove(0);
        let results = reaching_definitions(&g);
        // `y` is defined inside the try body; an exception can be
        // raised after that definition, so the handler's `return y`
        // sees it — handlers are reachable from every try-body block,
        // not just the entry.
        let y_use = results
            .iter()
            .find(|r| r.variable == "y")
            .expect("use of y in handler");
        assert!(
            y_use.reaching.iter().any(|d| d.pos.row == 3),
            "def at row 3 should reach handler use: {y_use:?}"
        );
    }

    #[test]
    fn class_body_contributes_creation_time_uses() {
        use strata_core::dataflow::reaching_definitions;
        let f = parse_str(
            "def f():\n    class C(Base, metaclass=Meta):\n        x = compute()\n        def m(self):\n            pass\n        class Inner(G):\n            y = g()\n    return C\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        let defs = all_defs(g);
        // The class name binds a local definition...
        assert!(defs.contains(&"C"), "defs: {defs:?}");
        // ...but body bindings are class attributes, not local defs.
        for bound in ["x", "m", "Inner", "y"] {
            assert!(!defs.contains(&bound), "unexpected def {bound}: {defs:?}");
        }
        let uses = all_uses(g);
        for v in ["Base", "Meta", "compute", "G", "g"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
        // The class definition reaches `return C`.
        let results = reaching_definitions(g);
        let c_use = results
            .iter()
            .find(|r| r.variable == "C")
            .expect("use of C in return");
        assert!(
            c_use.reaching.iter().any(|d| d.pos.row == 1),
            "class def should reach return C: {c_use:?}"
        );
    }

    #[test]
    fn class_body_compound_statements_contribute_uses() {
        let f = parse_str(
            "def f():\n    class C:\n        if flag:\n            x = compute()\n        for i in items:\n            y = i\n    return C\n",
        );
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        for v in ["flag", "compute", "items"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
    }

    #[test]
    fn break_inside_try_runs_finally_before_loop_exit() {
        use strata_core::dataflow::reaching_definitions;
        let f = parse_str(
            "def f():\n    for i in range(3):\n        try:\n            x = i\n            break\n        finally:\n            y = x\n    return y\n",
        );
        let g = function_graphs(&f).remove(0);
        // The `y = x` finally body runs on the break path: `y` is
        // defined and reaches `return y` (row 7).
        let results = reaching_definitions(&g);
        let y_reach = results
            .iter()
            .find(|r| r.variable == "y" && r.use_pos.row == 7)
            .expect("use of y in return y");
        assert!(
            y_reach.reaching.iter().any(|d| d.pos.row == 6),
            "finally def should reach return y: {y_reach:?}"
        );
    }

    #[test]
    fn return_inside_try_runs_finally() {
        use strata_core::dataflow::reaching_definitions;
        let f = parse_str(
            "def f():\n    a = 0\n    try:\n        return a\n    finally:\n        b = a\n",
        );
        let g = function_graphs(&f).remove(0);
        // `b = a` in the finally body is reachable from `a = 0` on the
        // return path — previously `finally` only ran on the join
        // path, which is unreachable when the body always returns.
        let results = reaching_definitions(&g);
        assert!(results
            .iter()
            .any(|r| { r.variable == "a" && r.use_pos.row == 5 && !r.reaching.is_empty() }));
    }

    #[test]
    fn match_subject_and_bodies() {
        let f = parse_str(
            "def f(v):\n    match v:\n        case 1:\n            x = 'one'\n        case _:\n            x = 'other'\n    return x\n",
        );
        let g = function_graphs(&f).remove(0);
        let uses = all_uses(&g);
        assert!(uses.contains(&"v"));
        let x_defs = g
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .filter(|d| d.variable == "x")
            .count();
        assert_eq!(x_defs, 2);
    }

    #[test]
    fn comprehension_target_is_not_a_def() {
        let f = parse_str("def f(xs):\n    ys = [x * 2 for x in xs]\n    return ys\n");
        let g = function_graphs(&f).remove(0);
        // `x` is comprehension-local: not defined by the enclosing fn,
        // but `xs` is a use and `ys` is defined then used.
        let defs = all_defs(&g);
        assert!(!defs.contains(&"x"));
        assert!(defs.contains(&"ys"));
        let uses = all_uses(&g);
        assert!(uses.contains(&"xs"));
        assert!(uses.contains(&"ys"));
    }

    #[test]
    fn nested_function_gets_own_graph() {
        let f = parse_str("def outer():\n    def inner():\n        return 1\n    return inner()\n");
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        assert!(graphs.iter().any(|g| g.name == "outer"));
        assert!(graphs.iter().any(|g| g.name == "inner"));
        // The outer CFG does not analyze inner's body: `inner` is a use
        // (called) but `return 1` produces no defs in outer.
        let outer = graph_for(&graphs, "outer");
        assert!(all_uses(outer).contains(&"inner"));
    }

    #[test]
    fn nested_def_free_vars_are_capture_uses() {
        let f = parse_str(
            "def f():\n    x = 1\n    def g():\n        z = 2\n        return x + y + z\n    return g\n",
        );
        let graphs = function_graphs(&f);
        let f_uses = all_uses(graph_for(&graphs, "f"));
        // `x`/`y` are free variables of `g`: capture uses of `f`.
        assert!(f_uses.contains(&"x"), "uses: {f_uses:?}");
        assert!(f_uses.contains(&"y"), "uses: {f_uses:?}");
        // `g`'s own local `z` is not a capture of `f`.
        assert!(!f_uses.contains(&"z"), "uses: {f_uses:?}");
    }

    #[test]
    fn class_method_free_vars_are_capture_uses() {
        let f = parse_str(
            "def f():\n    x = 1\n    class C:\n        def m(self):\n            return x\n    return C\n",
        );
        let graphs = function_graphs(&f);
        let f_uses = all_uses(graph_for(&graphs, "f"));
        assert!(f_uses.contains(&"x"), "uses: {f_uses:?}");
    }

    #[test]
    fn lambda_gets_own_graph() {
        let f = parse_str("def f():\n    g = lambda x, y=1: x + y + z\n    return g\n");
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        // Parameters are entry defs; the body contributes uses.
        let defs = all_defs(lit);
        assert!(defs.contains(&"x"), "missing param def x: {defs:?}");
        assert!(defs.contains(&"y"), "missing param def y: {defs:?}");
        let uses = all_uses(lit);
        for v in ["x", "y", "z"] {
            assert!(uses.contains(&v), "missing use {v}: {uses:?}");
        }
        // `z` is a free variable of the lambda: a use of `f` too.
        // Parameters `x`/`y` have reaching defs inside the lambda and
        // are not captures.
        let f_uses = all_uses(graph_for(&graphs, "f"));
        assert!(f_uses.contains(&"z"), "uses: {f_uses:?}");
        assert!(!f_uses.contains(&"x"), "uses: {f_uses:?}");
        assert!(f_uses.contains(&"g"));
    }

    #[test]
    fn nested_lambdas_get_separate_graphs() {
        let f = parse_str("f = lambda: lambda: h()\n");
        let graphs = function_graphs(&f);
        assert_eq!(graphs.len(), 2);
        let names: std::collections::HashSet<_> = graphs.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names.len(), 2, "lambda names must be unique");
        // `h` is a use of the inner lambda; being free there, it
        // propagates to the outer lambda's captures as well.
        let with_h: Vec<_> = graphs
            .iter()
            .filter(|g| all_uses(g).contains(&"h"))
            .collect();
        assert_eq!(with_h.len(), 2, "both lambdas should use h");
        assert!(with_h.iter().all(|g| g.name.starts_with("<lambda@")));
    }

    #[test]
    fn lambda_walrus_target_binds_in_lambda_scope() {
        let f = parse_str("def f():\n    g = lambda: (x := compute())\n    return g\n");
        let graphs = function_graphs(&f);
        let lit = graphs
            .iter()
            .find(|g| g.name.starts_with("<lambda@"))
            .expect("lambda graph");
        // `x :=` binds in the lambda's own scope: the lambda graph
        // records `compute` as a use and `x` as a definition.
        let uses = all_uses(lit);
        assert!(uses.contains(&"compute"), "uses: {uses:?}");
        assert!(all_defs(lit).contains(&"x"), "defs: {:?}", all_defs(lit));
        // It does not leak to the enclosing function.
        let outer = graph_for(&graphs, "f");
        assert!(!all_defs(outer).contains(&"x"));
    }

    #[test]
    fn reaching_defs_on_fixture_report() {
        use strata_core::dataflow::reaching_definitions;
        let f = PythonFile::parse(&fixture("scripts/report.py")).unwrap();
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "main");
        let results = reaching_definitions(g);
        assert!(!results.is_empty());
        // `path` parameter reaches its uses.
        let path_uses: Vec<_> = results.iter().filter(|r| r.variable == "path").collect();
        assert!(!path_uses.is_empty());
        for u in path_uses {
            assert!(!u.reaching.is_empty(), "param def should reach uses");
        }
    }

    #[test]
    fn dead_stores_on_python_cfg() {
        use strata_core::dataflow::dead_stores;
        let f = parse_str("def f():\n    x = 1\n    y = 2\n    return y\n");
        let g = function_graphs(&f).remove(0);
        let stores = dead_stores(&g);
        assert_eq!(stores.len(), 1);
        assert_eq!(stores[0].variable, "x");
    }

    #[test]
    fn constant_values_recorded_and_propagated() {
        use strata_core::dataflow::constant_propagation;
        let f = parse_str(
            "def f():\n\
            \tx = 5\n\
            \ty = x\n\
            \tz = x + 1\n\
            \tn = -3\n\
            \treturn x + y + z + n\n",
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

        let facts = constant_propagation(&g);
        let by_var: std::collections::HashMap<&str, &ConstValue> = facts
            .iter()
            .map(|f| (f.variable.as_str(), &f.value))
            .collect();
        assert_eq!(by_var.get("x"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("y"), Some(&&ConstValue::Int(5)));
        assert_eq!(by_var.get("n"), Some(&&ConstValue::Int(-3)));
        assert_eq!(by_var.get("z"), Some(&&ConstValue::Int(6)));
    }

    /// `None` lowers to `ConstValue::Null` so `null-analysis` can prove
    /// definitely-null uses (roadmap 2D/D6 item 4).
    #[test]
    fn none_literal_records_null_value() {
        let f = parse_str("def f():\n\tx = None\n\treturn x\n");
        let g = function_graphs(&f).remove(0);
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

    /// Compound expressions in read positions (assignment RHS,
    /// conditions, call arguments, return values) are recorded as
    /// `ExprUse`s, and `available_expressions` reports per-site
    /// availability.
    #[test]
    fn records_compound_expression_uses() {
        use strata_core::dataflow::available_expressions;

        let f = parse_str(
            "def f(a, b):\n\
            \ts = a + b\n\
            \tif a + b > 0:\n\
            \t\tg(a + b)\n\
            \treturn a * b\n",
        );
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

    /// `if`/`elif`/`while` conditions record [`BranchGuard`]s; the
    /// `not` operator summarizes too, and `branch_pruning` reports
    /// the statically-false edges.
    #[test]
    fn records_branch_guards_and_prunes_dead_edges() {
        use strata_core::dataflow::branch_pruning;

        let f = parse_str(
            "def f(x):\n\
             \x20   flag = False\n\
             \x20   n = 0\n\
             \x20   if flag:\n\
             \x20       n = 1\n\
             \x20   elif x == 5:\n\
             \x20       n = 2\n\
             \x20   while flag:\n\
             \x20       n = 3\n\
             \x20   if not flag:\n\
             \x20       n = 4\n\
             \x20   return n\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");

        let guards: Vec<Expr> = g.branches.iter().map(|b| b.guard.clone()).collect();
        let is_flag = |e: &Expr| matches!(e, Expr::Var(v) if v == "flag");
        assert!(guards.iter().any(&is_flag));
        // `not flag` records a Unary-Not guard.
        assert!(guards
            .iter()
            .any(|e| { matches!(e, Expr::Unary { op: UnOp::Not, .. }) }));

        let dead = branch_pruning(g);
        assert!(!dead.is_empty());
        // Every dead edge is a `flag`-true edge or a `not flag`
        // false-edge; the `x == 5` elif stays live (x unknown).
        assert!(dead.iter().all(|d| {
            is_flag(&d.guard)
                || matches!(&d.guard, Expr::Unary { op: UnOp::Not, expr } if matches!(**expr, Expr::Unary { op: UnOp::Not, .. }))
        }));
    }

    /// `x = a if c else b` lowers to real branches: each arm binds
    /// the target with its own `DefValue`, so interval analysis sees
    /// `[1, 2]` at later uses instead of `Top`.
    #[test]
    fn conditional_expression_binds_per_arm_values() {
        use strata_core::dataflow::interval_analysis;

        let f = parse_str(
            "def f(c):\n\
            \x20   x = 1 if c else 2\n\
            \x20   y: int = 10 if c else 20\n\
            \x20   z = x + y\n\
            \x20   return z\n",
        );
        let g = function_graphs(&f).remove(0);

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

        let facts = interval_analysis(&g);
        let x_use = facts
            .iter()
            .find(|f| f.variable == "x")
            .expect("expected interval fact for x");
        assert_eq!((x_use.lo, x_use.hi), (Some(1), Some(2)));
        let y_use = facts
            .iter()
            .find(|f| f.variable == "y")
            .expect("expected interval fact for y");
        assert_eq!((y_use.lo, y_use.hi), (Some(10), Some(20)));
    }

    /// Non-identifier targets and augmented assignments keep the
    /// flat lowering (no arm split).
    #[test]
    fn conditional_expression_stays_flat_for_non_identifier_targets() {
        let f = parse_str(
            "def f(c, d):\n\
            \x20   d[0] = 1 if c else 2\n\
            \x20   x = 0\n\
            \x20   x += 1 if c else 2\n\
            \x20   return x\n",
        );
        let g = function_graphs(&f).remove(0);
        // No conditional-expression arm blocks: `d` never gets a
        // per-arm def and `x` keeps a single flat def.
        assert_eq!(
            g.blocks
                .iter()
                .flat_map(|b| b.statements.iter())
                .flat_map(|s| s.defs.iter())
                .filter(|d| d.variable == "x")
                .count(),
            2
        );
    }

    // ---- interprocedural summary evidence (2D/D4) ----

    fn all_calls(g: &FunctionGraph) -> Vec<&CallRecord> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.calls.iter())
            .collect()
    }

    fn all_returns(g: &FunctionGraph) -> Vec<&ReturnValue> {
        g.blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.returns.iter())
            .collect()
    }

    #[test]
    fn params_and_qualifier_recorded() {
        let f = parse_str(
            "class A:\n    def m(self, x, *args, y=1):\n        def inner(z):\n            return z\n        return inner(x)\n",
        );
        let graphs = function_graphs(&f);
        let m = graph_for(&graphs, "m");
        assert_eq!(m.qualifier.as_deref(), Some("A::m"));
        assert_eq!(m.params, vec!["self", "x", "args", "y"]);
        // Parameter defs carry `x = x` values so summary seeds reach
        // return expressions.
        let self_def = m
            .blocks
            .iter()
            .flat_map(|b| b.statements.iter())
            .flat_map(|s| s.defs.iter())
            .find(|d| d.variable == "self")
            .expect("self def");
        assert_eq!(self_def.value, Some(DefValue::Var("self".to_string())));
        let inner = graph_for(&graphs, "inner");
        assert_eq!(inner.qualifier.as_deref(), Some("A::m::inner"));
        assert_eq!(inner.params, vec!["z"]);
    }

    #[test]
    fn calls_and_returns_recorded() {
        let f = parse_str("def f(a):\n    b = g(1, a + 2)\n    h.attr(3)\n    return b\n");
        let g = function_graphs(&f).remove(0);
        let calls = all_calls(&g);
        assert_eq!(calls.len(), 2, "calls: {calls:?}");
        assert_eq!(calls[0].callee, "g");
        assert!(!calls[0].method);
        assert_eq!(calls[0].args.len(), 2);
        assert_eq!(calls[0].args[0], Some(Expr::Const(ConstValue::Int(1))));
        assert_eq!(calls[1].callee, "h.attr");
        assert!(calls[1].method);
        assert_eq!(calls[1].receiver, Some(Expr::Var("h".to_string())));
        let rets = all_returns(&g);
        assert_eq!(rets.len(), 1);
        assert_eq!(rets[0].expr, Some(Expr::Var("b".to_string())));
        assert!(!rets[0].unit);
    }

    #[test]
    fn bare_return_is_unit_exit() {
        let f = parse_str("def f():\n    return\n");
        let g = function_graphs(&f).remove(0);
        let rets = all_returns(&g);
        assert_eq!(rets.len(), 1);
        assert!(rets[0].unit);
        assert_eq!(rets[0].expr, None);
    }

    #[test]
    fn keyword_and_splat_args_truncate_positionals() {
        let f = parse_str("def f():\n    g(1, x=2)\n    h(*args)\n    i(1, *rest, 2)\n");
        let g = function_graphs(&f).remove(0);
        let calls = all_calls(&g);
        assert_eq!(calls.len(), 3, "calls: {calls:?}");
        // `g(1, x=2)`: args stop at the keyword argument.
        assert_eq!(calls[0].args.len(), 1);
        assert_eq!(calls[0].args[0], Some(Expr::Const(ConstValue::Int(1))));
        // `h(*args)`: nothing aligns.
        assert!(calls[1].args.is_empty());
        // `i(1, *rest, 2)`: only the leading positional aligns.
        assert_eq!(calls[2].args.len(), 1);
    }

    #[test]
    fn nested_scope_calls_stay_in_their_own_graphs() {
        let f =
            parse_str("def outer():\n    def inner():\n        return g()\n    return inner()\n");
        let graphs = function_graphs(&f);
        let outer = graph_for(&graphs, "outer");
        let inner = graph_for(&graphs, "inner");
        // `g()` belongs to `inner`; `outer` only sees `inner()`.
        assert_eq!(all_calls(inner).len(), 1);
        assert_eq!(all_calls(outer).len(), 1);
        assert_eq!(all_calls(outer)[0].callee, "inner");
    }

    #[test]
    fn function_id_records_canonical_entity() {
        let f = parse_str(
            "class A:\n    def m(self, x):\n        return x\n\ndef f(y):\n    return y\n",
        );
        let graphs = function_graphs(&f);
        assert_eq!(
            graph_for(&graphs, "f").function_id.as_deref(),
            Some("function:t.py::f")
        );
        assert_eq!(
            graph_for(&graphs, "m").function_id.as_deref(),
            Some("function:t.py::A::m")
        );
        // Deferred contexts (lambdas) have no call-graph entity.
        let lam = parse_str("g = lambda x: x\n");
        assert!(function_graphs(&lam)[0].function_id.is_none());
    }

    /// `try`/`except` handler edges are recorded as `error_edges`
    /// (capability X9 producers).
    #[test]
    fn try_except_records_error_edges() {
        let f = parse_str("def f():\n    try:\n        g()\n    except Exception:\n        h()\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert!(!g.error_edges.is_empty());
        // Every error edge targets the handler entry — the block
        // containing the `h` call.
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

    /// Uncaught `raise` marks a propagation exit; `return` inside a
    /// handler does not (X9 propagation-exit annotations).
    #[test]
    fn raise_marks_propagation_exit_return_does_not() {
        let f = parse_str(
            "def f():\n    try:\n        g()\n    except Exception:\n        raise\n\n\
             def h():\n    try:\n        g()\n    except Exception:\n        return 0\n",
        );
        let graphs = function_graphs(&f);
        let f = graph_for(&graphs, "f");
        assert_eq!(f.propagation_exits.len(), 1);
        let raise_block = f.propagation_exits.iter().next().unwrap();
        assert!(f.blocks[*raise_block].successors.is_empty());
        let h = graph_for(&graphs, "h");
        assert!(h.propagation_exits.is_empty());
    }

    #[test]
    fn for_range_records_induction_bounds() {
        let f = parse_str(
            "def f(n):\n    s = 0\n    for i in range(n):\n        s += i\n    return s\n",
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
    fn for_range_start_stop_step_forms() {
        // `range(1, n)` → start 1; `range(0, n, 2)` records (step is
        // a positive constant — interval bounds stay sound); explicit
        // `range(a, b)` leaves both bounds as variable summaries.
        let f = parse_str("def f(n):\n    for i in range(1, n):\n        g(i)\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);
        assert!(matches!(
            g.inductions[0].start,
            Some(Expr::Const(ConstValue::Int(1)))
        ));
        assert!(matches!(&g.inductions[0].end, Some(Expr::Var(v)) if v == "n"));

        let f = parse_str("def f(n):\n    for i in range(0, n, 2):\n        g(i)\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);

        let f = parse_str("def f(a, b):\n    for i in range(a, b):\n        g(i)\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);
        assert!(matches!(&g.inductions[0].start, Some(Expr::Var(v)) if v == "a"));
        assert!(matches!(&g.inductions[0].end, Some(Expr::Var(v)) if v == "b"));
    }

    #[test]
    fn for_range_descending_step_records_induction() {
        // `range(n, 0, -1)` counts down toward the exclusive stop —
        // `descending` inverts the bound roles (`start` upper,
        // `end` lower).
        let f = parse_str("def f(n):\n    for i in range(n, 0, -1):\n        g(i)\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert!(ind.descending);
        assert!(!ind.inclusive);
        assert!(matches!(&ind.start, Some(Expr::Var(v)) if v == "n"));
        assert!(matches!(ind.end, Some(Expr::Const(ConstValue::Int(0)))));

        // `range(10, 0, -2)` with literal bounds records too.
        let f = parse_str("def f():\n    for i in range(10, 0, -2):\n        g(i)\n");
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);
        assert!(g.inductions[0].descending);
    }

    #[test]
    fn while_induction_records_bounds() {
        // `while i < n: g(i); i += 1` — ascending; `i -= 1` under
        // `i > 0` records descending.
        let f = parse_str(
            "def f(n):\n    i = 0\n    while i < n:\n        g(i)\n        i += 1\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert_eq!(ind.var, "i");
        assert!(!ind.descending);
        assert!(!ind.inclusive);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(0)))));
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));

        let f = parse_str(
            "def f():\n    i = 10\n    while i > 0:\n        g(i)\n        i -= 1\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert!(ind.descending);
        assert!(matches!(ind.start, Some(Expr::Const(ConstValue::Int(10)))));
        assert!(matches!(ind.end, Some(Expr::Const(ConstValue::Int(0)))));
    }

    #[test]
    fn while_induction_accepts_spelled_out_and_inclusive() {
        // `i = i + k` spells the same value shape as `i += k`;
        // `<=`/`>=` mark the end bound inclusive.
        let f = parse_str(
            "def f(n):\n    i = 0\n    while i <= n:\n        g(i)\n        i = i + 2\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);
        assert!(g.inductions[0].inclusive);
        assert!(!g.inductions[0].descending);

        let f = parse_str(
            "def f(n):\n    i = 10\n    while i >= n:\n        g(i)\n        i = i - 1\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1);
        assert!(g.inductions[0].descending);
        assert!(g.inductions[0].inclusive);
    }

    #[test]
    fn while_induction_accepts_flipped_comparisons() {
        // `n > i` ≡ `i < n` (ascending); `0 < i` ≡ `i > 0`
        // (descending) — the variable may sit on either side.
        let f = parse_str(
            "def f(n):\n    i = 0\n    while n > i:\n        g(i)\n        i += 1\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert!(!ind.descending);
        assert!(!ind.inclusive);
        assert!(matches!(&ind.end, Some(Expr::Var(v)) if v == "n"));

        let f = parse_str(
            "def f(n):\n    i = 10\n    while 0 < i:\n        g(i)\n        i -= 1\n    return i\n",
        );
        let graphs = function_graphs(&f);
        let g = graph_for(&graphs, "f");
        assert_eq!(g.inductions.len(), 1, "inductions: {:?}", g.inductions);
        let ind = &g.inductions[0];
        assert!(ind.descending);
        assert!(matches!(ind.end, Some(Expr::Const(ConstValue::Int(0)))));
    }

    #[test]
    fn while_induction_rejects_unmodeled_shapes() {
        for src in [
            // Nonlinear step.
            "def f(n):\n    i = 1\n    while i < n:\n        g(i)\n        i *= 2\n",
            // Bitwise compound assign carries no value summary.
            "def f(n):\n    i = 0\n    while i < n:\n        g(i)\n        i <<= 1\n",
            // Descending condition with an ascending step.
            "def f(n):\n    i = 10\n    while i > n:\n        g(i)\n        i += 1\n",
            // A use after the update could observe the post-step
            // value.
            "def f(n):\n    i = 0\n    while i < n:\n        i += 1\n        g(i)\n",
            // Two updates in the region are not a single step.
            "def f(n):\n    i = 0\n    while i < n:\n        g(i)\n        i += 1\n        i += 1\n",
            // Non-constant step.
            "def f(n, k):\n    i = 0\n    while i < n:\n        g(i)\n        i += k\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }

    #[test]
    fn for_range_rejects_unmodeled_shapes() {
        for src in [
            // Zero step is not a valid range.
            "def f(n):\n    for i in range(0, n, 0):\n        g(i)\n",
            // Non-constant step.
            "def f(n, k):\n    for i in range(0, n, k):\n        g(i)\n",
            // Splat arity is unknowable.
            "def f(xs):\n    for i in range(*xs):\n        g(i)\n",
            // Keyword argument.
            "def f(n):\n    for i in range(stop=n):\n        g(i)\n",
            // Not `range`.
            "def f(xs):\n    for i in xs:\n        g(i)\n",
            "def f(n):\n    for i in itertools.count():\n        g(i)\n",
            // Tuple target is not a single variable.
            "def f(n):\n    for i, j in enumerate(range(n)):\n        g(i)\n",
        ] {
            let f = parse_str(src);
            let graphs = function_graphs(&f);
            let g = graph_for(&graphs, "f");
            assert!(g.inductions.is_empty(), "src: {src}");
        }
    }
}
