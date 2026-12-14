//! Meson build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of a `meson.build` file into a
//! [`MesonModel`]: `project()` metadata (name, languages, version,
//! `default_options`), build targets (`executable`, `library`,
//! `shared_library`, `static_library`, `both_libraries`, `jar`),
//! `custom_target()` outputs, `configure_file()` generated outputs,
//! `dependency()` references, `run_command()` invocations,
//! `generator()` definitions, `subdir()` recursion, and options-file
//! declarations (`meson.options` preferred over `meson_options.txt`).
//!
//! # Documented subset and approximations
//!
//! - Meson syntax is Python-like: `#` comments, single-quoted strings
//!   (with `\'`, `\\`, `\n`, `\t`, `\r` escapes and `'''` multiline
//!   strings; double-quoted strings are accepted leniently), integer
//!   literals, arrays `[...]`, dictionaries `{k: v}`, function calls
//!   `f(args, kwarg: value)`, method calls `obj.method(...)`, index
//!   `x[y]`, unary `not`/`-`/`+`, binary `or`/`and`/comparisons/`+`/`-`/
//!   `*`/`/`/`%`, and `cond ? a : b`.
//! - Variables (`x = expr`, `x += expr`) evaluate a documented subset
//!   of expressions: literals, arrays, dicts, `files()`,
//!   `include_directories()`, `get_option()`, `get_variable()`,
//!   `dependency()` (as a name string), `configure_file()` (as its
//!   output name), `+` concatenation, integer arithmetic, comparisons,
//!   `not`, and ternaries with decidable conditions. Everything else —
//!   method calls, `run_command()`/`generator()` result objects,
//!   `configuration_data()`, `and`/`or`/`in` short-circuit logic —
//!   evaluates to [`MValue::Unknown`]. `run_command()` and
//!   `generator()` *calls* are recorded on the model
//!   ([`MesonModel::run_commands`]/[`MesonModel::generators`]) wherever
//!   they appear — statement/assignment position, nested inside method
//!   receivers (`run_command(...).stdout().strip()`), call arguments,
//!   collection items, and `if`/`foreach` expressions.
//! - `if`/`elif`/`else`/`endif` conditions that evaluate to a boolean
//!   (or `"true"`/`"false"` string, e.g. feature options) select a
//!   single branch; undecidable conditions keep the over-approximation
//!   of processing every arm. `foreach var : iterable` iterates
//!   evaluable arrays (dictionaries yield their keys; multi-variable
//!   loops destructure array items); non-iterable values get a single
//!   pass.
//! - `subdir('dir')` processes `<dir>/meson.build` recursively with a
//!   copy of the parent's variables (Meson subdir scope: children see
//!   parent variables; child assignments do not leak back). Each file
//!   is processed at most once (cycle guard via canonical paths).
//! - `meson.options` (Meson >= 1.1 name) or `meson_options.txt`
//!   (same syntax) beside the entry `meson.build` is parsed for
//!   `option()` declarations; `meson.options` wins when both exist
//!   (newer Meson rejects the pair outright — recorded as an
//!   approximation). `get_option('name')` resolves against it.
//! - Statements with side effects we do not model (`test()`,
//!   `benchmark()`, `install_*()`, `run_target()`, `alias_target()`,
//!   `summary()`, `message()`, `warning()`, `error()`, `assert()`,
//!   `vcs_tag()`, etc.) are ignored.

use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A parsed Meson option declaration from `meson_options.txt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MesonOption {
    /// Option name.
    pub name: String,
    /// Option type as written (`'string'`, `'boolean'`, `'combo'`,
    /// `'integer'`, `'array'`).
    pub kind: String,
    /// Default value rendered as a string.
    pub value: String,
    /// Optional description.
    pub description: Option<String>,
}

/// The kind of a Meson build target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum MesonTargetKind {
    /// `executable()`.
    Executable,
    /// `library()` (build-type dependent).
    Library,
    /// `shared_library()`.
    SharedLibrary,
    /// `static_library()`.
    StaticLibrary,
    /// `both_libraries()` (shared + static).
    BothLibraries,
    /// `jar()`.
    Jar,
    /// `custom_target()`.
    CustomTarget,
}

impl MesonTargetKind {
    /// Stable name for reporting.
    pub fn name(self) -> &'static str {
        match self {
            MesonTargetKind::Executable => "executable",
            MesonTargetKind::Library => "library",
            MesonTargetKind::SharedLibrary => "shared_library",
            MesonTargetKind::StaticLibrary => "static_library",
            MesonTargetKind::BothLibraries => "both_libraries",
            MesonTargetKind::Jar => "jar",
            MesonTargetKind::CustomTarget => "custom_target",
        }
    }
}

/// A build target declared in a `meson.build` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MesonTarget {
    /// Target name (first positional argument).
    pub name: String,
    /// Target kind.
    pub kind: MesonTargetKind,
    /// Source files (positional arguments after the name, flattened
    /// through `files()`/arrays where evaluable).
    pub sources: Vec<String>,
    /// `include_directories:` entries.
    pub include_directories: Vec<String>,
    /// `dependencies:` entries that evaluated to plain names.
    pub dependencies: Vec<String>,
    /// `install:` flag (default `false`).
    pub install: bool,
    /// `custom_target()` `output:` files (empty for other kinds).
    pub outputs: Vec<String>,
    /// `custom_target()` `input:` files (empty for other kinds).
    /// Generator `.process()` results contribute their declared
    /// `output:` names.
    pub inputs: Vec<String>,
    /// `custom_target()` `command:` entries flattened to strings
    /// (empty for other kinds) with `@INPUT@`/`@OUTPUT@`/
    /// `@INPUT<n>@`/`@OUTPUT<n>@` placeholders expanded against the
    /// declared `input:`/`output:` lists. Generator objects themselves
    /// are not rendered.
    pub command: Vec<String>,
    /// `meson.build` file that declared the target.
    pub file: PathBuf,
}

/// A `run_command()` invocation recorded from the build files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MesonRunCommand {
    /// Program (first argument) rendered as a string.
    pub program: String,
    /// Remaining arguments flattened to strings.
    pub args: Vec<String>,
    /// `check: true` — a non-zero exit aborts configuration.
    pub check: bool,
    /// `capture: true` — stdout/stderr are captured on the result.
    pub capture: bool,
}

/// A `generator()` definition recorded from the build files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MesonGenerator {
    /// Generator script (first argument) rendered as a string.
    pub script: String,
    /// `arguments:` entries flattened to strings.
    pub arguments: Vec<String>,
    /// `output:` names.
    pub outputs: Vec<String>,
}

/// The parsed Meson build model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MesonModel {
    /// The entry `meson.build` path.
    pub manifest: PathBuf,
    /// `project()` name.
    pub project_name: Option<String>,
    /// `project(version:)` value.
    pub project_version: Option<String>,
    /// `project()` language arguments.
    pub languages: Vec<String>,
    /// `project(default_options:)` entries (`key=value`).
    pub default_options: BTreeMap<String, String>,
    /// Declared targets across the entry file and followed `subdir()`s.
    pub targets: Vec<MesonTarget>,
    /// `configure_file()` output paths.
    pub configure_outputs: Vec<String>,
    /// `dependency()` names referenced by `subdir()`-level calls or
    /// target `dependencies:` kwargs.
    pub dependencies: Vec<String>,
    /// `subdir()` arguments encountered (as written).
    pub subdirs: Vec<String>,
    /// Options declared in the sibling options file, if any.
    pub options: Vec<MesonOption>,
    /// Which options file supplied `options` (`"meson.options"` or
    /// `"meson_options.txt"`), relative to the manifest directory.
    pub options_file: Option<String>,
    /// `run_command()` invocations in execution order (statement and
    /// assignment positions; calls inside `if`/`foreach` conditions
    /// are evaluated but not recorded).
    pub run_commands: Vec<MesonRunCommand>,
    /// `generator()` definitions in execution order.
    pub generators: Vec<MesonGenerator>,
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Int(i64),
    Punct(&'static str),
    Newline,
    Eof,
}

fn lex(src: &str) -> io::Result<Vec<Tok>> {
    let err = |msg: String| io::Error::new(io::ErrorKind::InvalidData, msg);
    let mut toks = Vec::new();
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '#' => {
                while let Some(&c2) = chars.peek() {
                    if c2 == '\n' {
                        break;
                    }
                    chars.next();
                }
            }
            '\n' => toks.push(Tok::Newline),
            c if c.is_whitespace() => {}
            '\'' | '"' => {
                let quote = c;
                // Triple-quoted multiline string.
                if chars.peek() == Some(&quote) {
                    chars.next();
                    if chars.peek() == Some(&quote) {
                        chars.next();
                        let mut s = String::new();
                        let mut closed = false;
                        while let Some(c2) = chars.next() {
                            if c2 == quote {
                                if chars.peek() == Some(&quote) {
                                    chars.next();
                                    if chars.peek() == Some(&quote) {
                                        chars.next();
                                        closed = true;
                                        break;
                                    }
                                    // Two quotes not followed by a third:
                                    // literal quotes inside the string.
                                    s.push(quote);
                                    s.push(quote);
                                    continue;
                                }
                                s.push(quote);
                                continue;
                            }
                            s.push(c2);
                        }
                        if !closed {
                            return Err(err("unterminated triple-quoted string".to_string()));
                        }
                        toks.push(Tok::Str(s));
                        continue;
                    }
                    // `''` / `""` empty string.
                    toks.push(Tok::Str(String::new()));
                    continue;
                }
                let mut s = String::new();
                loop {
                    match chars.next() {
                        None => return Err(err("unterminated string".to_string())),
                        Some('\\') => match chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some('r') => s.push('\r'),
                            Some('\\') => s.push('\\'),
                            Some('\'') => s.push('\''),
                            Some('"') => s.push('"'),
                            Some(c2) => {
                                s.push('\\');
                                s.push(c2);
                            }
                            None => return Err(err("unterminated string".to_string())),
                        },
                        Some(c2) if c2 == quote => break,
                        Some(c2) => s.push(c2),
                    }
                }
                toks.push(Tok::Str(s));
            }
            c if c.is_ascii_digit() => {
                let mut digits = c.to_string();
                while matches!(chars.peek(), Some(c2) if c2.is_ascii_digit()) {
                    digits.push(chars.next().unwrap());
                }
                let v: i64 = digits
                    .parse()
                    .map_err(|_| err(format!("invalid integer literal {digits}")))?;
                toks.push(Tok::Int(v));
            }
            c if c.is_alphabetic() || c == '_' => {
                let mut ident = c.to_string();
                while matches!(chars.peek(), Some(c2) if c2.is_alphanumeric() || *c2 == '_') {
                    ident.push(chars.next().unwrap());
                }
                toks.push(Tok::Ident(ident));
            }
            '+' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct("+="));
                } else {
                    toks.push(Tok::Punct("+"));
                }
            }
            '-' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct("-="));
                } else {
                    toks.push(Tok::Punct("-"));
                }
            }
            '=' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct("=="));
                } else {
                    toks.push(Tok::Punct("="));
                }
            }
            '!' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct("!="));
                } else {
                    return Err(err("unexpected character '!'".to_string()));
                }
            }
            '<' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct("<="));
                } else {
                    toks.push(Tok::Punct("<"));
                }
            }
            '>' => {
                if chars.peek() == Some(&'=') {
                    chars.next();
                    toks.push(Tok::Punct(">="));
                } else {
                    toks.push(Tok::Punct(">"));
                }
            }
            '(' => toks.push(Tok::Punct("(")),
            ')' => toks.push(Tok::Punct(")")),
            '[' => toks.push(Tok::Punct("[")),
            ']' => toks.push(Tok::Punct("]")),
            '{' => toks.push(Tok::Punct("{")),
            '}' => toks.push(Tok::Punct("}")),
            ',' => toks.push(Tok::Punct(",")),
            ':' => toks.push(Tok::Punct(":")),
            '*' => toks.push(Tok::Punct("*")),
            '/' => toks.push(Tok::Punct("/")),
            '%' => toks.push(Tok::Punct("%")),
            '.' => toks.push(Tok::Punct(".")),
            '?' => toks.push(Tok::Punct("?")),
            _ => return Err(err(format!("unexpected character {c:?}"))),
        }
    }
    toks.push(Tok::Eof);
    Ok(toks)
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Lit(Lit),
    Var(String),
    Array(Vec<Expr>),
    Dict(Vec<(String, Expr)>),
    Index(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>, Vec<(String, Expr)>),
    Method(Box<Expr>, String, Vec<Expr>, Vec<(String, Expr)>),
    Unary {
        op: String,
        expr: Box<Expr>,
    },
    BinOp {
        op: String,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then: Box<Expr>,
        otherwise: Box<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Lit {
    Str(String),
    Int(i64),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
enum Stmt {
    Assign { name: String, expr: Expr },
    Expr(Expr),
    If(Expr),
    Elif(Expr),
    Else,
    EndIf,
    Foreach { vars: Vec<String>, iterable: Expr },
    EndFor,
}

/// Maximum expression nesting depth the parser accepts (roadmap
/// 4.4 input hardening): the recursive-descent expression grammar
/// recurses once per nesting level (parentheses, arrays, dicts,
/// indexes, call args, ternary branches, unary chains), so a hostile
/// `meson.build` with pathologically deep nesting must error rather
/// than overflow the stack. Downstream `eval`/`record_nested_calls`
/// recurse over the same `Expr` trees and inherit the bound. Each
/// level costs ~10 recursive-descent frames, so the bound stays low
/// enough to be safe on small thread stacks.
const MAX_EXPR_DEPTH: usize = 64;

struct Parser {
    toks: Vec<Tok>,
    i: usize,
    depth: usize,
}

type ArgList = (Vec<Expr>, Vec<(String, Expr)>);

impl Parser {
    fn new(toks: Vec<Tok>) -> Self {
        Parser {
            toks,
            i: 0,
            depth: 0,
        }
    }

    /// Run `f` one expression-nesting level deeper, erroring past
    /// [`MAX_EXPR_DEPTH`].
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        self.depth += 1;
        if self.depth > MAX_EXPR_DEPTH {
            self.depth -= 1;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expression depth limit exceeded",
            ));
        }
        let r = f(self);
        self.depth -= 1;
        r
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.i.min(self.toks.len() - 1)]
    }

    fn peek_at(&self, n: usize) -> &Tok {
        &self.toks[(self.i + n).min(self.toks.len() - 1)]
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.i < self.toks.len() - 1 {
            self.i += 1;
        }
        t
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Tok::Newline) {
            self.next();
        }
    }

    fn expect_punct(&mut self, p: &'static str) -> io::Result<()> {
        match self.next() {
            Tok::Punct(q) if q == p => Ok(()),
            t => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("expected '{p}', found {t:?}"),
            )),
        }
    }

    fn at_ident(&self, name: &str) -> bool {
        matches!(self.peek(), Tok::Ident(s) if s == name)
    }

    /// Parse a full file into statements. Block keywords produce
    /// marker statements; the interpreter ignores them (transparent
    /// over-approximation).
    fn parse_file(&mut self) -> io::Result<Vec<Stmt>> {
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            match self.peek().clone() {
                Tok::Eof => break,
                Tok::Newline => {
                    self.next();
                }
                Tok::Ident(ref kw) if kw == "if" || kw == "elif" => {
                    let is_if = kw == "if";
                    self.next();
                    let cond = self.parse_expr()?;
                    stmts.push(if is_if {
                        Stmt::If(cond)
                    } else {
                        Stmt::Elif(cond)
                    });
                    self.skip_to_newline();
                }
                Tok::Ident(ref kw) if kw == "else" => {
                    self.next();
                    stmts.push(Stmt::Else);
                    self.skip_to_newline();
                }
                Tok::Ident(ref kw) if kw == "endif" => {
                    self.next();
                    stmts.push(Stmt::EndIf);
                    self.skip_to_newline();
                }
                Tok::Ident(ref kw) if kw == "foreach" => {
                    self.next();
                    // `foreach var[, var...] : iterable` — multi-variable
                    // loops destructure array items positionally.
                    let mut vars = Vec::new();
                    while let Tok::Ident(name) = self.next() {
                        vars.push(name);
                        if !matches!(self.peek(), Tok::Punct(",")) {
                            break;
                        }
                        self.next();
                    }
                    self.expect_punct(":")?;
                    let iterable = self.parse_expr()?;
                    stmts.push(Stmt::Foreach { vars, iterable });
                    self.skip_to_newline();
                }
                Tok::Ident(ref kw) if kw == "endforeach" => {
                    self.next();
                    stmts.push(Stmt::EndFor);
                    self.skip_to_newline();
                }
                _ => {
                    // Assignment: `name = expr`, `name += expr`,
                    // `name -= expr`, `name *= expr`, etc. Compound
                    // assignments are rewritten as `name = name <op> expr`.
                    if let Tok::Ident(name) = self.peek().clone() {
                        let assign = match self.peek_at(1) {
                            Tok::Punct("=") => Some(("", 1)),
                            Tok::Punct("+=") => Some(("+", 1)),
                            Tok::Punct("-=") => Some(("-", 1)),
                            Tok::Punct("*") | Tok::Punct("/") | Tok::Punct("%")
                                if matches!(self.peek_at(2), Tok::Punct("=")) =>
                            {
                                match self.peek_at(1) {
                                    Tok::Punct(op) => Some((*op, 2)),
                                    _ => None,
                                }
                            }
                            _ => None,
                        };
                        if let Some((op, op_tokens)) = assign {
                            self.next(); // ident
                            for _ in 0..op_tokens {
                                self.next(); // op punct(s)
                            }
                            let rhs = self.parse_expr()?;
                            let expr = if op.is_empty() {
                                rhs
                            } else {
                                Expr::BinOp {
                                    op: op.trim_end_matches('=').to_string(),
                                    lhs: Box::new(Expr::Var(name.clone())),
                                    rhs: Box::new(rhs),
                                }
                            };
                            stmts.push(Stmt::Assign { name, expr });
                            self.skip_to_newline();
                            continue;
                        }
                    }
                    let expr = self.parse_expr()?;
                    stmts.push(Stmt::Expr(expr));
                    self.skip_to_newline();
                }
            }
        }
        Ok(stmts)
    }

    /// Skip tokens until a newline or EOF (error-tolerant statement end).
    fn skip_to_newline(&mut self) {
        loop {
            match self.peek() {
                Tok::Newline | Tok::Eof => break,
                _ => {
                    self.next();
                }
            }
        }
    }

    fn parse_expr(&mut self) -> io::Result<Expr> {
        self.nested(|p| p.parse_ternary())
    }

    fn parse_ternary(&mut self) -> io::Result<Expr> {
        let cond = self.parse_or()?;
        if matches!(self.peek(), Tok::Punct("?")) {
            self.next();
            let then = self.parse_expr()?;
            self.expect_punct(":")?;
            let otherwise = self.parse_expr()?;
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then: Box::new(then),
                otherwise: Box::new(otherwise),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_or(&mut self) -> io::Result<Expr> {
        let mut lhs = self.parse_and()?;
        while self.at_ident("or") {
            self.next();
            let rhs = self.parse_and()?;
            lhs = Expr::BinOp {
                op: "or".to_string(),
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> io::Result<Expr> {
        let mut lhs = self.parse_cmp()?;
        while self.at_ident("and") {
            self.next();
            let rhs = self.parse_cmp()?;
            lhs = Expr::BinOp {
                op: "and".to_string(),
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> io::Result<Expr> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Tok::Punct("==") => Some("=="),
                Tok::Punct("!=") => Some("!="),
                Tok::Punct("<=") => Some("<="),
                Tok::Punct(">=") => Some(">="),
                Tok::Punct("<") => Some("<"),
                Tok::Punct(">") => Some(">"),
                Tok::Ident(s) if s == "in" => Some("in"),
                Tok::Ident(s) if s == "not" => {
                    if matches!(self.peek_at(1), Tok::Ident(s2) if s2 == "in") {
                        Some("not in")
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let Some(op) = op else { break };
            if op == "not in" {
                self.next();
                self.next();
            } else {
                self.next();
            }
            let rhs = self.parse_add()?;
            lhs = Expr::BinOp {
                op: op.to_string(),
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> io::Result<Expr> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Tok::Punct("+") => "+",
                Tok::Punct("-") => "-",
                _ => break,
            };
            self.next();
            let rhs = self.parse_mul()?;
            lhs = Expr::BinOp {
                op: op.to_string(),
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> io::Result<Expr> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Tok::Punct("*") => "*",
                Tok::Punct("/") => "/",
                Tok::Punct("%") => "%",
                _ => break,
            };
            self.next();
            let rhs = self.parse_unary()?;
            lhs = Expr::BinOp {
                op: op.to_string(),
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> io::Result<Expr> {
        if self.at_ident("not") {
            self.next();
            let expr = self.nested(|p| p.parse_unary())?;
            return Ok(Expr::Unary {
                op: "not".to_string(),
                expr: Box::new(expr),
            });
        }
        match self.peek() {
            Tok::Punct("-") | Tok::Punct("+") => {
                let op = match self.next() {
                    Tok::Punct("-") => "-",
                    _ => "+",
                };
                let expr = self.nested(|p| p.parse_unary())?;
                Ok(Expr::Unary {
                    op: op.to_string(),
                    expr: Box::new(expr),
                })
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> io::Result<Expr> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Tok::Punct(".") => {
                    self.next();
                    let method = match self.next() {
                        Tok::Ident(m) => m,
                        t => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("expected method name after '.', found {t:?}"),
                            ))
                        }
                    };
                    if matches!(self.peek(), Tok::Punct("(")) {
                        let (args, kwargs) = self.parse_args()?;
                        expr = Expr::Method(Box::new(expr), method, args, kwargs);
                    } else {
                        expr = Expr::Method(Box::new(expr), method, vec![], vec![]);
                    }
                }
                Tok::Punct("[") => {
                    self.next();
                    let index = self.parse_expr()?;
                    self.expect_punct("]")?;
                    expr = Expr::Index(Box::new(expr), Box::new(index));
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> io::Result<Expr> {
        match self.next() {
            Tok::Str(s) => Ok(Expr::Lit(Lit::Str(s))),
            Tok::Int(v) => Ok(Expr::Lit(Lit::Int(v))),
            Tok::Ident(s) if s == "true" => Ok(Expr::Lit(Lit::Bool(true))),
            Tok::Ident(s) if s == "false" => Ok(Expr::Lit(Lit::Bool(false))),
            Tok::Ident(name) => {
                if matches!(self.peek(), Tok::Punct("(")) {
                    let (args, kwargs) = self.parse_args()?;
                    Ok(Expr::Call(Box::new(Expr::Var(name)), args, kwargs))
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::Punct("(") => {
                let e = self.parse_expr()?;
                self.expect_punct(")")?;
                Ok(e)
            }
            Tok::Punct("[") => {
                let mut items = Vec::new();
                self.skip_newlines();
                if matches!(self.peek(), Tok::Punct("]")) {
                    self.next();
                    return Ok(Expr::Array(items));
                }
                loop {
                    items.push(self.parse_expr()?);
                    self.skip_newlines();
                    match self.next() {
                        Tok::Punct(",") => {
                            self.skip_newlines();
                        }
                        Tok::Punct("]") => break,
                        t => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("expected ',' or ']' in array, found {t:?}"),
                            ))
                        }
                    }
                }
                Ok(Expr::Array(items))
            }
            Tok::Punct("{") => {
                let mut entries = Vec::new();
                self.skip_newlines();
                if matches!(self.peek(), Tok::Punct("}")) {
                    self.next();
                    return Ok(Expr::Dict(entries));
                }
                loop {
                    let key = match self.next() {
                        Tok::Ident(k) | Tok::Str(k) => k,
                        t => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("expected dict key, found {t:?}"),
                            ))
                        }
                    };
                    self.expect_punct(":")?;
                    let value = self.parse_expr()?;
                    entries.push((key, value));
                    self.skip_newlines();
                    match self.next() {
                        Tok::Punct(",") => {
                            self.skip_newlines();
                        }
                        Tok::Punct("}") => break,
                        t => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!("expected ',' or '}}' in dict, found {t:?}"),
                            ))
                        }
                    }
                }
                Ok(Expr::Dict(entries))
            }
            t => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("expected expression, found {t:?}"),
            )),
        }
    }

    /// Parse `(args..., kwarg: value, ...)` after the opening paren was
    /// already consumed? No — caller has NOT consumed '('; this parses
    /// the parenthesized argument list including parens.
    fn parse_args(&mut self) -> io::Result<ArgList> {
        self.expect_punct("(")?;
        let mut args = Vec::new();
        let mut kwargs = Vec::new();
        self.skip_newlines();
        if matches!(self.peek(), Tok::Punct(")")) {
            self.next();
            return Ok((args, kwargs));
        }
        loop {
            self.skip_newlines();
            // Kwarg: `ident:` or `'string':` — a bare key token directly
            // followed by ':'.
            let is_kwarg = matches!(self.peek(), Tok::Ident(_) | Tok::Str(_))
                && matches!(self.peek_at(1), Tok::Punct(":"));
            if is_kwarg {
                let key = match self.next() {
                    Tok::Ident(k) | Tok::Str(k) => k,
                    _ => unreachable!(),
                };
                self.expect_punct(":")?;
                let value = self.parse_expr()?;
                kwargs.push((key, value));
            } else {
                args.push(self.parse_expr()?);
            }
            self.skip_newlines();
            match self.next() {
                Tok::Punct(",") => continue,
                Tok::Punct(")") => break,
                t => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("expected ',' or ')' in arguments, found {t:?}"),
                    ))
                }
            }
        }
        Ok((args, kwargs))
    }
}

impl std::fmt::Display for Tok {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Tok::Ident(s) | Tok::Str(s) => write!(f, "{s:?}"),
            Tok::Int(v) => write!(f, "{v}"),
            Tok::Punct(p) => write!(f, "'{p}'"),
            Tok::Newline => write!(f, "newline"),
            Tok::Eof => write!(f, "end of file"),
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

/// A Meson value after best-effort evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum MValue {
    /// String literal or string-valued expression.
    Str(String),
    /// Integer literal.
    Int(i64),
    /// Boolean literal or comparison result.
    Bool(bool),
    /// Array literal or `files()`/`include_directories()` result.
    Array(Vec<MValue>),
    /// Dictionary literal.
    Dict(BTreeMap<String, MValue>),
    /// `run_command()` result bound to a variable: index into
    /// [`MesonModel::run_commands`] plus the `check:` flag.
    RunCommand { index: usize, check: bool },
    /// `generator()` result bound to a variable: the declared
    /// `output:` names, used by `.process()`.
    Generator(Vec<String>),
    /// Anything not evaluable in the documented subset.
    Unknown,
}

/// Options table: name -> stringified default value.
type Options = BTreeMap<String, String>;

fn eval(e: &Expr, vars: &BTreeMap<String, MValue>, opts: &Options) -> MValue {
    match e {
        Expr::Lit(Lit::Str(s)) => MValue::Str(s.clone()),
        Expr::Lit(Lit::Int(v)) => MValue::Int(*v),
        Expr::Lit(Lit::Bool(b)) => MValue::Bool(*b),
        Expr::Var(name) => vars.get(name).cloned().unwrap_or(MValue::Unknown),
        Expr::Array(items) => MValue::Array(items.iter().map(|i| eval(i, vars, opts)).collect()),
        Expr::Dict(entries) => MValue::Dict(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), eval(v, vars, opts)))
                .collect(),
        ),
        Expr::Index(..) => MValue::Unknown,
        Expr::Unary { op, expr } => {
            let v = eval(expr, vars, opts);
            match (op.as_str(), v) {
                ("not", MValue::Bool(b)) => MValue::Bool(!b),
                ("-", MValue::Int(i)) => {
                    i.checked_neg().map(MValue::Int).unwrap_or(MValue::Unknown)
                }
                ("+", MValue::Int(i)) => MValue::Int(i),
                _ => MValue::Unknown,
            }
        }
        Expr::BinOp { op, lhs, rhs } => {
            let l = eval(lhs, vars, opts);
            let r = eval(rhs, vars, opts);
            eval_binop(op, l, r)
        }
        Expr::Ternary {
            cond,
            then,
            otherwise,
        } => match eval(cond, vars, opts) {
            MValue::Bool(true) => eval(then, vars, opts),
            MValue::Bool(false) => eval(otherwise, vars, opts),
            _ => MValue::Unknown,
        },
        Expr::Call(func, args, kwargs) => eval_call(func, args, kwargs, vars, opts),
        Expr::Method(recv, method, ..) => eval_method(&eval(recv, vars, opts), method),
    }
}

/// Best-effort evaluation of methods on result objects.
///
/// `run_command()` results expose `returncode()`, which is `0` when
/// `check: true` (a non-zero exit would have aborted configuration);
/// captured output text is never known statically. `generator()`
/// `.process()` returns the declared `output:` names — per-input
/// `@INPUT@` expansion is not modeled.
fn eval_method(recv: &MValue, method: &str) -> MValue {
    match (recv, method) {
        (MValue::RunCommand { check: true, .. }, "returncode") => MValue::Int(0),
        (MValue::Generator(outputs), "process") => {
            MValue::Array(outputs.iter().map(|o| MValue::Str(o.clone())).collect())
        }
        _ => MValue::Unknown,
    }
}

fn eval_binop(op: &str, l: MValue, r: MValue) -> MValue {
    use MValue::*;
    match (op, &l, &r) {
        ("+", Str(a), Str(b)) => Str(format!("{a}{b}")),
        ("+", Array(a), Array(b)) => {
            let mut out = a.clone();
            out.extend(b.iter().cloned());
            Array(out)
        }
        ("+", Int(a), Int(b)) => a.checked_add(*b).map(Int).unwrap_or(Unknown),
        ("-", Int(a), Int(b)) => a.checked_sub(*b).map(Int).unwrap_or(Unknown),
        ("*", Int(a), Int(b)) => a.checked_mul(*b).map(Int).unwrap_or(Unknown),
        ("/", Int(a), Int(b)) if *b != 0 => a.checked_div(*b).map(Int).unwrap_or(Unknown),
        ("%", Int(a), Int(b)) if *b != 0 => a.checked_rem(*b).map(Int).unwrap_or(Unknown),
        // `==`/`!=` on an unknown operand stays unknown: folding it
        // to a boolean would wrongly decide `if` arms.
        ("==", a, b) if !matches!(a, Unknown) && !matches!(b, Unknown) => Bool(a == b),
        ("!=", a, b) if !matches!(a, Unknown) && !matches!(b, Unknown) => Bool(a != b),
        ("<", Int(a), Int(b)) => Bool(a < b),
        ("<=", Int(a), Int(b)) => Bool(a <= b),
        (">", Int(a), Int(b)) => Bool(a > b),
        (">=", Int(a), Int(b)) => Bool(a >= b),
        ("<", Str(a), Str(b)) => Bool(a < b),
        ("<=", Str(a), Str(b)) => Bool(a <= b),
        (">", Str(a), Str(b)) => Bool(a > b),
        (">=", Str(a), Str(b)) => Bool(a >= b),
        _ => Unknown,
    }
}

fn kwarg<'a>(kwargs: &'a [(String, Expr)], name: &str) -> Option<&'a Expr> {
    kwargs.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

fn eval_call(
    func: &Expr,
    args: &[Expr],
    kwargs: &[(String, Expr)],
    vars: &BTreeMap<String, MValue>,
    opts: &Options,
) -> MValue {
    let Expr::Var(name) = func else {
        return MValue::Unknown;
    };
    match name.as_str() {
        // List-of-strings producers used for sources and include dirs.
        "files" | "include_directories" | "incdir" => {
            MValue::Array(args.iter().map(|a| eval(a, vars, opts)).collect())
        }
        "get_option" => {
            if let Some(Expr::Lit(Lit::Str(n))) = args.first() {
                opts.get(n)
                    .map(|v| MValue::Str(v.clone()))
                    .unwrap_or(MValue::Unknown)
            } else {
                MValue::Unknown
            }
        }
        "get_variable" => {
            if let Some(Expr::Lit(Lit::Str(n))) = args.first() {
                vars.get(n).cloned().unwrap_or(MValue::Unknown)
            } else {
                MValue::Unknown
            }
        }
        // `dependency('name')` evaluates to the dependency name so it
        // flows through `dependencies:` kwargs as a string.
        "dependency" => match args.first() {
            Some(Expr::Lit(Lit::Str(n))) => MValue::Str(n.clone()),
            _ => MValue::Unknown,
        },
        // `configure_file()` returns the output file name.
        "configure_file" => {
            let out = kwarg(kwargs, "output").or_else(|| args.get(1));
            match out.map(|e| eval(e, vars, opts)) {
                Some(MValue::Str(s)) => MValue::Str(s),
                _ => MValue::Unknown,
            }
        }
        _ => MValue::Unknown,
    }
}

/// Truthiness of an evaluated `if` condition. Meson requires boolean
/// conditions; `"true"`/`"false"` strings (e.g. stringified feature
/// options) are accepted as a documented approximation. Anything else
/// is unknown.
fn cond_truthy(v: &MValue) -> Option<bool> {
    match v {
        MValue::Bool(b) => Some(*b),
        MValue::Str(s) => match s.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Collect the arms of an `if`/`elif`/`else`/`endif` chain starting at
/// `stmts[if_idx]` (`Stmt::If`). Returns `(cond, body_start, body_end)`
/// per arm — `cond` is `None` for `else` — plus the index just past
/// `endif` (or `stmts.len()` when unclosed).
fn collect_if_arms(
    stmts: &[Stmt],
    if_idx: usize,
    if_cond: Expr,
) -> (Vec<(Option<Expr>, usize, usize)>, usize) {
    let mut arms = vec![(Some(if_cond), if_idx + 1, if_idx + 1)];
    let mut depth = 0usize;
    let mut j = if_idx + 1;
    while j < stmts.len() {
        match &stmts[j] {
            Stmt::If(_) => depth += 1,
            Stmt::EndIf => {
                if depth == 0 {
                    let last = arms.last_mut().unwrap();
                    last.2 = j;
                    return (arms, j + 1);
                }
                depth -= 1;
            }
            Stmt::Elif(cond) if depth == 0 => {
                let last = arms.last_mut().unwrap();
                last.2 = j;
                arms.push((Some(cond.clone()), j + 1, j + 1));
            }
            Stmt::Else if depth == 0 => {
                let last = arms.last_mut().unwrap();
                last.2 = j;
                arms.push((None, j + 1, j + 1));
            }
            _ => {}
        }
        j += 1;
    }
    let last = arms.last_mut().unwrap();
    last.2 = stmts.len();
    (arms, stmts.len())
}

/// Body range `(start, end)` and next index for a `foreach` statement
/// at `stmts[for_idx]`, skipping nested `foreach`/`endforeach` pairs.
fn collect_for_body(stmts: &[Stmt], for_idx: usize) -> (usize, usize, usize) {
    let mut depth = 0usize;
    let mut j = for_idx + 1;
    while j < stmts.len() {
        match &stmts[j] {
            Stmt::Foreach { .. } => depth += 1,
            Stmt::EndFor => {
                if depth == 0 {
                    return (for_idx + 1, j, j + 1);
                }
                depth -= 1;
            }
            _ => {}
        }
        j += 1;
    }
    (for_idx + 1, stmts.len(), stmts.len())
}

/// Flatten an evaluated value into strings (for sources, include
/// dirs, dependency names). Arrays flatten one level; non-string
/// scalars are stringified only for integers.
fn strings_of(v: &MValue) -> Vec<String> {
    match v {
        MValue::Str(s) => vec![s.clone()],
        MValue::Int(i) => vec![i.to_string()],
        MValue::Array(items) => items.iter().flat_map(strings_of).collect(),
        _ => Vec::new(),
    }
}

fn value_to_string(v: &MValue) -> String {
    match v {
        MValue::Str(s) => s.clone(),
        MValue::Int(i) => i.to_string(),
        MValue::Bool(b) => b.to_string(),
        MValue::Array(items) => items
            .iter()
            .map(value_to_string)
            .collect::<Vec<_>>()
            .join(","),
        MValue::RunCommand { .. } | MValue::Generator(_) | MValue::Dict(_) | MValue::Unknown => {
            String::new()
        }
    }
}

// ---------------------------------------------------------------------------
// Interpreter
// ---------------------------------------------------------------------------

struct Interp<'a> {
    model: &'a mut MesonModel,
    options: &'a Options,
    visited: &'a mut HashSet<PathBuf>,
}

const MAX_SUBDIR_DEPTH: usize = 32;

/// Expand `custom_target()` command placeholders against the target's
/// declared `input:`/`output:` lists: `@INPUT@`/`@OUTPUT@` become the
/// space-joined lists, `@INPUT<n>@`/`@OUTPUT<n>@` the n-th entry
/// (0-based). Out-of-range indices stay verbatim.
fn expand_placeholders(cmd: &str, inputs: &[String], outputs: &[String]) -> String {
    let mut out = cmd.to_string();
    for (i, inp) in inputs.iter().enumerate() {
        out = out.replace(&format!("@INPUT{i}@"), inp);
    }
    for (i, o) in outputs.iter().enumerate() {
        out = out.replace(&format!("@OUTPUT{i}@"), o);
    }
    out.replace("@INPUT@", &inputs.join(" "))
        .replace("@OUTPUT@", &outputs.join(" "))
}

impl<'a> Interp<'a> {
    /// Process one `meson.build` file. `vars` is the incoming scope —
    /// callers pass a clone for `subdir()` children.
    fn run_file(
        &mut self,
        path: &Path,
        vars: &mut BTreeMap<String, MValue>,
        depth: usize,
    ) -> io::Result<()> {
        if depth > MAX_SUBDIR_DEPTH {
            return Ok(());
        }
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if !self.visited.insert(canonical) {
            return Ok(());
        }
        let src = fs::read_to_string(path)?;
        let toks = lex(&src)?;
        let mut parser = Parser::new(toks);
        let stmts = parser.parse_file()?;
        self.exec_stmts(&stmts, path, vars, depth)?;
        Ok(())
    }

    /// Execute a statement list, resolving `if`/`elif`/`else`/`endif`
    /// and `foreach`/`endforeach` blocks. Decidable conditions select
    /// a single branch; unknown conditions keep the over-approximation
    /// of processing every arm. `foreach` iterates evaluable arrays
    /// (dictionaries iterate their keys); non-iterable values get a
    /// single pass.
    fn exec_stmts(
        &mut self,
        stmts: &[Stmt],
        file: &Path,
        vars: &mut BTreeMap<String, MValue>,
        depth: usize,
    ) -> io::Result<()> {
        let mut i = 0;
        while i < stmts.len() {
            match &stmts[i] {
                Stmt::If(cond) => {
                    let (arms, next) = collect_if_arms(stmts, i, cond.clone());
                    let mut decided = false;
                    for (arm_cond, start, end) in arms {
                        if decided {
                            break;
                        }
                        match arm_cond {
                            // `else` is terminal.
                            None => {
                                self.exec_stmts(&stmts[start..end], file, vars, depth)?;
                                decided = true;
                            }
                            Some(e) => {
                                self.record_nested_calls(&e, false, file, vars, depth)?;
                                match cond_truthy(&eval(&e, vars, self.options)) {
                                    Some(true) => {
                                        self.exec_stmts(&stmts[start..end], file, vars, depth)?;
                                        decided = true;
                                    }
                                    Some(false) => {}
                                    // Unknown: process the body without
                                    // deciding the chain.
                                    None => {
                                        self.exec_stmts(&stmts[start..end], file, vars, depth)?;
                                    }
                                }
                            }
                        }
                    }
                    i = next;
                }
                Stmt::Foreach {
                    vars: names,
                    iterable,
                } => {
                    let (start, end, next) = collect_for_body(stmts, i);
                    self.record_nested_calls(iterable, false, file, vars, depth)?;
                    let items = match eval(iterable, vars, self.options) {
                        MValue::Array(items) => items,
                        MValue::Dict(d) => d.keys().map(|k| MValue::Str(k.clone())).collect(),
                        other => vec![other],
                    };
                    for item in items {
                        let saved: Vec<Option<MValue>> =
                            names.iter().map(|n| vars.get(n).cloned()).collect();
                        if names.len() > 1 {
                            // Multi-variable foreach destructures array
                            // items positionally.
                            if let MValue::Array(elems) = &item {
                                for (idx, n) in names.iter().enumerate() {
                                    vars.insert(
                                        n.clone(),
                                        elems.get(idx).cloned().unwrap_or(MValue::Unknown),
                                    );
                                }
                            } else {
                                for n in names {
                                    vars.insert(n.clone(), MValue::Unknown);
                                }
                            }
                        } else if let Some(n) = names.first() {
                            vars.insert(n.clone(), item);
                        }
                        self.exec_stmts(&stmts[start..end], file, vars, depth)?;
                        for (n, old) in names.iter().zip(saved) {
                            match old {
                                Some(v) => {
                                    vars.insert(n.clone(), v);
                                }
                                None => {
                                    vars.remove(n);
                                }
                            }
                        }
                    }
                    i = next;
                }
                stmt => {
                    self.exec(stmt, file, vars, depth)?;
                    i += 1;
                }
            }
        }
        Ok(())
    }

    fn exec(
        &mut self,
        stmt: &Stmt,
        file: &Path,
        vars: &mut BTreeMap<String, MValue>,
        depth: usize,
    ) -> io::Result<()> {
        match stmt {
            Stmt::Assign { name, expr } => {
                let v = eval(expr, vars, self.options);
                vars.insert(name.clone(), v);
                // `lib = static_library(...)` is the common Meson idiom:
                // the call still has model side effects, so dispatch it.
                if let Expr::Call(func, args, kwargs) = expr {
                    if let Expr::Var(fname) = func.as_ref() {
                        // `run_command()`/`generator()` results bind a
                        // value object (`.returncode()`, `.process()`).
                        if let Some(produced) =
                            self.exec_call(fname, args, kwargs, file, vars, depth)?
                        {
                            vars.insert(name.clone(), produced);
                        }
                    }
                }
                self.record_nested_calls(expr, matches!(expr, Expr::Call(..)), file, vars, depth)?;
            }
            Stmt::Expr(expr) => {
                if let Expr::Call(func, args, kwargs) = expr {
                    if let Expr::Var(fname) = func.as_ref() {
                        let _ = self.exec_call(fname, args, kwargs, file, vars, depth)?;
                    }
                }
                self.record_nested_calls(expr, matches!(expr, Expr::Call(..)), file, vars, depth)?;
            }
            // Block markers are consumed by `exec_stmts`.
            Stmt::If(_)
            | Stmt::Elif(_)
            | Stmt::Else
            | Stmt::EndIf
            | Stmt::Foreach { .. }
            | Stmt::EndFor => {}
        }
        Ok(())
    }

    /// Dispatch model side effects for calls nested inside an
    /// expression — method receivers (`run_command(...).stdout()`),
    /// call arguments, and collection items — which the top-level
    /// `Expr::Call` dispatch cannot see. `skip_root` suppresses
    /// dispatch for the outermost node, which `exec` already handled
    /// (and whose produced value is bound on assignment); children are
    /// always walked.
    fn record_nested_calls(
        &mut self,
        expr: &Expr,
        skip_root: bool,
        file: &Path,
        vars: &mut BTreeMap<String, MValue>,
        depth: usize,
    ) -> io::Result<()> {
        match expr {
            Expr::Call(func, args, kwargs) => {
                if !skip_root {
                    if let Expr::Var(name) = func.as_ref() {
                        let _ = self.exec_call(name, args, kwargs, file, vars, depth)?;
                    }
                }
                self.record_nested_calls(func, false, file, vars, depth)?;
                for a in args {
                    self.record_nested_calls(a, false, file, vars, depth)?;
                }
                for (_, v) in kwargs {
                    self.record_nested_calls(v, false, file, vars, depth)?;
                }
            }
            Expr::Method(recv, _, args, kwargs) => {
                self.record_nested_calls(recv, false, file, vars, depth)?;
                for a in args {
                    self.record_nested_calls(a, false, file, vars, depth)?;
                }
                for (_, v) in kwargs {
                    self.record_nested_calls(v, false, file, vars, depth)?;
                }
            }
            Expr::Array(items) => {
                for item in items {
                    self.record_nested_calls(item, false, file, vars, depth)?;
                }
            }
            Expr::Dict(entries) => {
                for (_, v) in entries {
                    self.record_nested_calls(v, false, file, vars, depth)?;
                }
            }
            Expr::Index(target, index) => {
                self.record_nested_calls(target, false, file, vars, depth)?;
                self.record_nested_calls(index, false, file, vars, depth)?;
            }
            Expr::Unary { expr, .. } => {
                self.record_nested_calls(expr, false, file, vars, depth)?;
            }
            Expr::BinOp { lhs, rhs, .. } => {
                self.record_nested_calls(lhs, false, file, vars, depth)?;
                self.record_nested_calls(rhs, false, file, vars, depth)?;
            }
            Expr::Ternary {
                cond,
                then,
                otherwise,
            } => {
                self.record_nested_calls(cond, false, file, vars, depth)?;
                self.record_nested_calls(then, false, file, vars, depth)?;
                self.record_nested_calls(otherwise, false, file, vars, depth)?;
            }
            Expr::Lit(_) | Expr::Var(_) => {}
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn exec_call(
        &mut self,
        name: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        file: &Path,
        vars: &mut BTreeMap<String, MValue>,
        depth: usize,
    ) -> io::Result<Option<MValue>> {
        match name {
            "project" => {
                if let Some(Expr::Lit(Lit::Str(n))) = args.first() {
                    self.model.project_name = Some(n.clone());
                }
                self.model.languages = args
                    .get(1..)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|a| match eval(a, vars, self.options) {
                        MValue::Str(s) => Some(s),
                        _ => None,
                    })
                    .collect();
                if let Some(v) = kwarg(kwargs, "version") {
                    self.model.project_version =
                        Some(value_to_string(&eval(v, vars, self.options)));
                }
                if let Some(v) = kwarg(kwargs, "default_options") {
                    for item in strings_of(&eval(v, vars, self.options)) {
                        if let Some((k, val)) = item.split_once('=') {
                            self.model
                                .default_options
                                .insert(k.to_string(), val.to_string());
                        }
                    }
                }
            }
            "executable" | "library" | "shared_library" | "static_library" | "both_libraries"
            | "jar" => {
                self.add_target(name, args, kwargs, file, vars)?;
            }
            "custom_target" => {
                self.add_custom_target(args, kwargs, file, vars)?;
            }
            "configure_file" => {
                let out = kwarg(kwargs, "output")
                    .or_else(|| args.get(1))
                    .map(|e| eval(e, vars, self.options));
                if let Some(MValue::Str(s)) = out {
                    if !self.model.configure_outputs.contains(&s) {
                        self.model.configure_outputs.push(s);
                    }
                }
            }
            "dependency" => {
                if let Some(Expr::Lit(Lit::Str(n))) = args.first() {
                    if !self.model.dependencies.contains(n) {
                        self.model.dependencies.push(n.clone());
                    }
                }
            }
            "subdir" => {
                if let Some(Expr::Lit(Lit::Str(d))) = args.first() {
                    self.model.subdirs.push(d.clone());
                    let child = file
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(d)
                        .join("meson.build");
                    if child.is_file() {
                        let mut child_vars = vars.clone();
                        self.run_file(&child, &mut child_vars, depth + 1)?;
                    }
                }
            }
            "run_command" => {
                let mut parts = Vec::new();
                for a in args {
                    parts.extend(strings_of(&eval(a, vars, self.options)));
                }
                if let Some((program, rest)) = parts.split_first() {
                    let flag = |name: &str| {
                        kwarg(kwargs, name)
                            .map(|e| matches!(eval(e, vars, self.options), MValue::Bool(true)))
                            .unwrap_or(false)
                    };
                    let check = flag("check");
                    self.model.run_commands.push(MesonRunCommand {
                        program: program.clone(),
                        args: rest.to_vec(),
                        check,
                        capture: flag("capture"),
                    });
                    return Ok(Some(MValue::RunCommand {
                        index: self.model.run_commands.len() - 1,
                        check,
                    }));
                }
            }
            "generator" => {
                let script = args
                    .first()
                    .map(|e| value_to_string(&eval(e, vars, self.options)))
                    .unwrap_or_default();
                if !script.is_empty() {
                    let kw_strings = |name: &str| {
                        kwarg(kwargs, name)
                            .map(|e| strings_of(&eval(e, vars, self.options)))
                            .unwrap_or_default()
                    };
                    let outputs = kw_strings("output");
                    self.model.generators.push(MesonGenerator {
                        script,
                        arguments: kw_strings("arguments"),
                        outputs: outputs.clone(),
                    });
                    return Ok(Some(MValue::Generator(outputs)));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn add_target(
        &mut self,
        fname: &str,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        file: &Path,
        vars: &BTreeMap<String, MValue>,
    ) -> io::Result<()> {
        let kind = match fname {
            "executable" => MesonTargetKind::Executable,
            "library" => MesonTargetKind::Library,
            "shared_library" => MesonTargetKind::SharedLibrary,
            "static_library" => MesonTargetKind::StaticLibrary,
            "both_libraries" => MesonTargetKind::BothLibraries,
            "jar" => MesonTargetKind::Jar,
            _ => unreachable!(),
        };
        let name = match args.first().map(|e| eval(e, vars, self.options)) {
            Some(MValue::Str(s)) => s,
            _ => return Ok(()),
        };
        let mut sources = Vec::new();
        for a in args.get(1..).unwrap_or(&[]) {
            sources.extend(strings_of(&eval(a, vars, self.options)));
        }
        let include_directories = kwarg(kwargs, "include_directories")
            .map(|e| strings_of(&eval(e, vars, self.options)))
            .unwrap_or_default();
        let dependencies = kwarg(kwargs, "dependencies")
            .map(|e| strings_of(&eval(e, vars, self.options)))
            .unwrap_or_default();
        let install = kwarg(kwargs, "install")
            .map(|e| matches!(eval(e, vars, self.options), MValue::Bool(true)))
            .unwrap_or(false);
        self.model.targets.push(MesonTarget {
            name,
            kind,
            sources,
            include_directories,
            dependencies,
            install,
            outputs: Vec::new(),
            inputs: Vec::new(),
            command: Vec::new(),
            file: file.to_path_buf(),
        });
        Ok(())
    }

    fn add_custom_target(
        &mut self,
        args: &[Expr],
        kwargs: &[(String, Expr)],
        file: &Path,
        vars: &BTreeMap<String, MValue>,
    ) -> io::Result<()> {
        let name = match args.first().map(|e| eval(e, vars, self.options)) {
            Some(MValue::Str(s)) => s,
            _ => return Ok(()),
        };
        let outputs = kwarg(kwargs, "output")
            .map(|e| strings_of(&eval(e, vars, self.options)))
            .unwrap_or_default();
        let install = kwarg(kwargs, "install")
            .map(|e| matches!(eval(e, vars, self.options), MValue::Bool(true)))
            .unwrap_or(false);
        let inputs = kwarg(kwargs, "input")
            .map(|e| strings_of(&eval(e, vars, self.options)))
            .unwrap_or_default();
        let command = kwarg(kwargs, "command")
            .map(|e| {
                strings_of(&eval(e, vars, self.options))
                    .iter()
                    .map(|c| expand_placeholders(c, &inputs, &outputs))
                    .collect()
            })
            .unwrap_or_default();
        self.model.targets.push(MesonTarget {
            name,
            kind: MesonTargetKind::CustomTarget,
            sources: Vec::new(),
            include_directories: Vec::new(),
            dependencies: Vec::new(),
            install,
            outputs,
            inputs,
            command,
            file: file.to_path_buf(),
        });
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

fn parse_stmts(path: &Path) -> io::Result<Vec<Stmt>> {
    let src = fs::read_to_string(path)?;
    let toks = lex(&src)?;
    Parser::new(toks).parse_file()
}

/// Parse `meson_options.txt`-style option declarations.
pub fn parse_options_file(path: &Path) -> io::Result<Vec<MesonOption>> {
    let stmts = parse_stmts(path)?;
    let mut options = Vec::new();
    let vars = BTreeMap::new();
    let opts = Options::new();
    for stmt in &stmts {
        if let Stmt::Expr(Expr::Call(func, args, kwargs)) = stmt {
            if let Expr::Var(fname) = func.as_ref() {
                if fname == "option" {
                    let name = match args.first().map(|e| eval(e, &vars, &opts)) {
                        Some(MValue::Str(s)) => s,
                        _ => continue,
                    };
                    let kind = kwarg(kwargs, "type")
                        .map(|e| value_to_string(&eval(e, &vars, &opts)))
                        .unwrap_or_default();
                    let value = kwarg(kwargs, "value")
                        .map(|e| value_to_string(&eval(e, &vars, &opts)))
                        .unwrap_or_default();
                    let description =
                        kwarg(kwargs, "description").and_then(|e| match eval(e, &vars, &opts) {
                            MValue::Str(s) => Some(s),
                            _ => None,
                        });
                    options.push(MesonOption {
                        name,
                        kind,
                        value,
                        description,
                    });
                }
            }
        }
    }
    Ok(options)
}

/// Parse a `meson.build` file (and its sibling options file —
/// `meson.options` preferred over `meson_options.txt`) into a
/// [`MesonModel`].
pub fn parse_meson(path: &Path) -> io::Result<MesonModel> {
    // Options live beside the entry meson.build.
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut options_path = dir.join("meson.options");
    let mut options_file = "meson.options";
    if !options_path.is_file() {
        options_path = dir.join("meson_options.txt");
        options_file = "meson_options.txt";
    }
    let mut options: Options = BTreeMap::new();
    let mut declared = Vec::new();
    if options_path.is_file() {
        declared = parse_options_file(&options_path)?;
        for o in &declared {
            options.insert(o.name.clone(), o.value.clone());
        }
    }

    let mut model = MesonModel {
        manifest: path.to_path_buf(),
        project_name: None,
        project_version: None,
        languages: Vec::new(),
        default_options: BTreeMap::new(),
        targets: Vec::new(),
        configure_outputs: Vec::new(),
        dependencies: Vec::new(),
        subdirs: Vec::new(),
        options: declared,
        options_file: options_path.is_file().then(|| options_file.to_string()),
        run_commands: Vec::new(),
        generators: Vec::new(),
    };
    let mut visited = HashSet::new();
    let mut vars = BTreeMap::new();
    {
        let mut interp = Interp {
            model: &mut model,
            options: &options,
            visited: &mut visited,
        };
        interp.run_file(path, &mut vars, 0)?;
    }
    // Union dependency names collected from target kwargs.
    let mut deps: Vec<String> = model
        .targets
        .iter()
        .flat_map(|t| t.dependencies.iter().cloned())
        .collect();
    deps.extend(model.dependencies.iter().cloned());
    deps.sort();
    deps.dedup();
    model.dependencies = deps;
    model.subdirs.sort();
    model.subdirs.dedup();
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(src: &str) -> io::Result<Vec<Stmt>> {
        Parser::new(lex(src)?).parse_file()
    }

    fn write_meson(dir: &Path, name: &str, src: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, src).unwrap();
        path
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-meson-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lexes_strings_comments_and_punct() {
        let toks = lex("# comment\nx = 'a\\'b' # tail\ny = [1, 2]\n").unwrap();
        assert!(toks.contains(&Tok::Ident("x".to_string())));
        assert!(toks.contains(&Tok::Str("a'b".to_string())));
        assert!(toks.contains(&Tok::Int(1)));
        assert!(toks.contains(&Tok::Int(2)));
    }

    #[test]
    fn parses_assignment_and_call() {
        let stmts = parse_str("x = 'a' + 'b'\nfoo('n', 's.c', kwarg: [1, 2])\n").unwrap();
        assert!(matches!(&stmts[0], Stmt::Assign { name, .. } if name == "x"));
        assert!(matches!(&stmts[1], Stmt::Expr(Expr::Call(..))));
    }

    #[test]
    fn parses_block_keywords() {
        let stmts = parse_str(
            "if x == 1\n  y = 2\nelif x == 2\nelse\nendif\nforeach i : [1,2]\nendforeach\n",
        )
        .unwrap();
        assert!(matches!(stmts[0], Stmt::If(..)));
        assert!(matches!(stmts[2], Stmt::Elif(..)));
        assert!(matches!(stmts[3], Stmt::Else));
        assert!(matches!(stmts[4], Stmt::EndIf));
        assert!(matches!(stmts[5], Stmt::Foreach { .. }));
        assert!(matches!(stmts[6], Stmt::EndFor));
    }

    #[test]
    fn if_elif_else_selects_decidable_branch() {
        let dir = temp_dir("if-branches");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('x', 'c')\nx = 2\nif x == 1\n  executable('one', 'a.c')\nelif x == 2\n  executable('two', 'b.c')\nelse\n  executable('other', 'c.c')\nendif\n",
        );
        let m = parse_meson(&path).unwrap();
        let names: Vec<&str> = m.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["two"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unknown_condition_keeps_all_branches() {
        let dir = temp_dir("if-unknown");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('x', 'c')\nif meson.is_cross_build()\n  executable('a', 'a.c')\nelse\n  executable('b', 'b.c')\nendif\n",
        );
        let m = parse_meson(&path).unwrap();
        let names: Vec<&str> = m.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn foreach_iterates_array_binding_loop_var() {
        let dir = temp_dir("foreach-array");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('x', 'c')\nforeach dep : ['m', 'pthread']\n  executable('app-' + dep, 'main.c', dependencies : dep)\nendforeach\n",
        );
        let m = parse_meson(&path).unwrap();
        let app_m = m.targets.iter().find(|t| t.name == "app-m").unwrap();
        assert_eq!(app_m.dependencies, vec!["m"]);
        let app_p = m.targets.iter().find(|t| t.name == "app-pthread").unwrap();
        assert_eq!(app_p.dependencies, vec!["pthread"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn foreach_multi_var_destructures_items() {
        let dir = temp_dir("foreach-multi");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('x', 'c')\nforeach name, src : [['a', 'a.c'], ['b', 'b.c']]\n  executable(name, src)\nendforeach\n",
        );
        let m = parse_meson(&path).unwrap();
        let names: Vec<&str> = m.targets.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn parses_kwargs_and_nested_calls() {
        let stmts = parse_str("executable('app', files('a.c', 'b.c'), include_directories: inc, dependencies: dependency('zlib'))\n").unwrap();
        match &stmts[0] {
            Stmt::Expr(Expr::Call(_, args, kwargs)) => {
                assert_eq!(args.len(), 2);
                assert!(kwargs.iter().any(|(k, _)| k == "include_directories"));
                assert!(kwargs.iter().any(|(k, _)| k == "dependencies"));
            }
            other => panic!("expected call, got {other:?}"),
        }
    }

    #[test]
    fn full_project_model() {
        let dir = temp_dir("full");
        let src = r#"
project('demo', 'c', 'cpp', version: '1.2.3', default_options: ['warning_level=3', 'c_std=c11'])

inc = include_directories('include', 'src')
sources = files('src/main.c', 'src/util.c')
executable('demo', sources, include_directories: inc, install: true)
shared_library('core', 'src/core.c', dependencies: dependency('threads'))
custom_target('gen', output: 'gen.h', command: ['gen.py'])
configure_file(input: 'config.h.in', output: 'config.h', configuration: [])
subdir('sub')
"#;
        let path = write_meson(&dir, "meson.build", src);
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("meson.build"), "static_library('sub', 'sub.c')\n").unwrap();

        let model = parse_meson(&path).unwrap();
        assert_eq!(model.project_name.as_deref(), Some("demo"));
        assert_eq!(model.project_version.as_deref(), Some("1.2.3"));
        assert_eq!(model.languages, vec!["c", "cpp"]);
        assert_eq!(
            model
                .default_options
                .get("warning_level")
                .map(String::as_str),
            Some("3")
        );
        assert_eq!(model.targets.len(), 4);
        let exe = model.targets.iter().find(|t| t.name == "demo").unwrap();
        assert_eq!(exe.kind, MesonTargetKind::Executable);
        assert_eq!(exe.sources, vec!["src/main.c", "src/util.c"]);
        assert_eq!(exe.include_directories, vec!["include", "src"]);
        assert!(exe.install);
        let lib = model.targets.iter().find(|t| t.name == "core").unwrap();
        assert_eq!(lib.kind, MesonTargetKind::SharedLibrary);
        assert_eq!(lib.dependencies, vec!["threads"]);
        let custom = model.targets.iter().find(|t| t.name == "gen").unwrap();
        assert_eq!(custom.kind, MesonTargetKind::CustomTarget);
        assert_eq!(custom.outputs, vec!["gen.h"]);
        let sublib = model.targets.iter().find(|t| t.name == "sub").unwrap();
        assert_eq!(sublib.kind, MesonTargetKind::StaticLibrary);
        assert_eq!(model.configure_outputs, vec!["config.h"]);
        assert_eq!(model.subdirs, vec!["sub"]);
        assert!(model.dependencies.contains(&"threads".to_string()));
    }

    #[test]
    fn options_file_and_get_option() {
        let dir = temp_dir("opts");
        write_meson(
            &dir,
            "meson_options.txt",
            "option('feature_x', type: 'boolean', value: true, description: 'enable x')\noption('mode', type: 'combo', choices: ['a','b'], value: 'a')\n",
        );
        let path = write_meson(
            &dir,
            "meson.build",
            "project('p', 'c')\nif get_option('feature_x')\n  executable('x', 'x.c')\nendif\n",
        );
        let model = parse_meson(&path).unwrap();
        assert_eq!(model.options.len(), 2);
        assert_eq!(model.options[0].name, "feature_x");
        assert_eq!(model.options[0].kind, "boolean");
        assert_eq!(model.options[0].value, "true");
        assert_eq!(model.options[0].description.as_deref(), Some("enable x"));
        // Transparent if-processing: the executable is collected.
        assert!(model.targets.iter().any(|t| t.name == "x"));
        assert_eq!(model.options_file.as_deref(), Some("meson_options.txt"));
    }

    #[test]
    fn meson_dot_options_preferred_over_txt() {
        // Meson >= 1.1 uses `meson.options`; when both files exist the
        // new name wins (real Meson rejects the pair — approximated).
        let dir = temp_dir("dotopts");
        write_meson(
            &dir,
            "meson_options.txt",
            "option('old_opt', type: 'boolean', value: false)\n",
        );
        write_meson(
            &dir,
            "meson.options",
            "option('new_opt', type: 'string', value: 'v')\n",
        );
        let path = write_meson(&dir, "meson.build", "project('p', 'c')\n");
        let model = parse_meson(&path).unwrap();
        assert_eq!(model.options.len(), 1);
        assert_eq!(model.options[0].name, "new_opt");
        assert_eq!(model.options_file.as_deref(), Some("meson.options"));
    }

    #[test]
    fn run_command_and_generator_recorded() {
        let dir = temp_dir("rcmd");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
git = run_command('git', 'describe', '--tags', check: true)
gen = generator('gen.py', arguments: ['--fast'], output: 'gen.c')
custom_target('gen', output: 'gen.c', command: [gen, '@INPUT@'])
"#,
        );
        let model = parse_meson(&path).unwrap();
        assert_eq!(model.run_commands.len(), 1);
        let rc = &model.run_commands[0];
        assert_eq!(rc.program, "git");
        assert_eq!(rc.args, vec!["describe", "--tags"]);
        assert!(rc.check);
        assert!(!rc.capture);
        assert_eq!(model.generators.len(), 1);
        let g = &model.generators[0];
        assert_eq!(g.script, "gen.py");
        assert_eq!(g.arguments, vec!["--fast"]);
        assert_eq!(g.outputs, vec!["gen.c"]);
    }

    #[test]
    fn run_command_result_methods() {
        let dir = temp_dir("rcres");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
rc = run_command('git', 'describe', check: true)
if rc.returncode() == 0
  executable('a', 'a.c')
else
  executable('b', 'b.c')
endif
"#,
        );
        let model = parse_meson(&path).unwrap();
        // `check: true` makes `returncode()` statically `0`, so the
        // `else` arm is dead.
        assert!(model.targets.iter().any(|t| t.name == "a"));
        assert!(!model.targets.iter().any(|t| t.name == "b"));
    }

    #[test]
    fn run_command_result_unknown_without_check() {
        let dir = temp_dir("rcunk");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
rc = run_command('git', 'describe')
if rc.returncode() == 0
  executable('a', 'a.c')
else
  executable('b', 'b.c')
endif
"#,
        );
        let model = parse_meson(&path).unwrap();
        // Without `check:` the return code is unknowable: both arms
        // are processed.
        assert!(model.targets.iter().any(|t| t.name == "a"));
        assert!(model.targets.iter().any(|t| t.name == "b"));
    }

    #[test]
    fn generator_process_wires_outputs() {
        let dir = temp_dir("genproc");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
gen = generator('gen.py', output: 'gen.c')
executable('e', 'main.c', gen.process('in.dat'))
custom_target('ct', input: gen.process('in.dat'), output: 'out.c',
              command: [gen, '@INPUT@', '@OUTPUT@'])
"#,
        );
        let model = parse_meson(&path).unwrap();
        let exe = model.targets.iter().find(|t| t.name == "e").unwrap();
        assert_eq!(exe.sources, vec!["main.c", "gen.c"]);
        let ct = model.targets.iter().find(|t| t.name == "ct").unwrap();
        assert_eq!(ct.inputs, vec!["gen.c"]);
        // The bare generator object is not rendered; `@INPUT@`/
        // `@OUTPUT@` expand against the declared input/output lists.
        assert_eq!(ct.command, vec!["gen.c", "out.c"]);
    }

    #[test]
    fn custom_target_command_expands_placeholders() {
        let dir = temp_dir("placeholders");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
custom_target('ct', input: ['a.in', 'b.in'], output: ['o1', 'o2'],
              command: ['tool', '@INPUT@', '@INPUT0@', '@OUTPUT1@', '@OUTPUT@', '@INPUT9@'])
"#,
        );
        let model = parse_meson(&path).unwrap();
        let ct = model.targets.iter().find(|t| t.name == "ct").unwrap();
        assert_eq!(
            ct.command,
            vec!["tool", "a.in b.in", "a.in", "o2", "o1 o2", "@INPUT9@",]
        );
    }

    #[test]
    fn subdir_cycle_is_guarded() {
        let dir = temp_dir("cycle");
        write_meson(&dir, "meson.build", "project('p', 'c')\nsubdir('a')\n");
        let a = dir.join("a");
        fs::create_dir_all(&a).unwrap();
        fs::write(
            a.join("meson.build"),
            "subdir('..')\nexecutable('a', 'a.c')\n",
        )
        .unwrap();
        let model = parse_meson(&dir.join("meson.build")).unwrap();
        assert!(model.targets.iter().any(|t| t.name == "a"));
    }

    #[test]
    fn variables_and_append() {
        let dir = temp_dir("vars");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('p', 'c')\nsrcs = files('a.c')\nsrcs += files('b.c')\nexecutable('app', srcs)\n",
        );
        let model = parse_meson(&path).unwrap();
        let exe = &model.targets[0];
        assert_eq!(exe.sources, vec!["a.c", "b.c"]);
    }

    #[test]
    fn unknown_expressions_do_not_panic() {
        let dir = temp_dir("unknown");
        let path = write_meson(
            &dir,
            "meson.build",
            "project('p', 'c')\nx = run_command('git', 'describe').stdout().strip()\nexecutable('e', x, dependencies: [dependency('foo'), meson.get_compiler('c')])\n",
        );
        let model = parse_meson(&path).unwrap();
        let exe = &model.targets[0];
        assert_eq!(exe.dependencies, vec!["foo"]);
        // The `run_command()` nested inside the `.stdout().strip()`
        // method chain is still recorded on the model.
        assert_eq!(model.run_commands.len(), 1);
        assert_eq!(model.run_commands[0].program, "git");
    }

    #[test]
    fn nested_calls_in_conditions_and_args_are_recorded() {
        let dir = temp_dir("nested");
        let path = write_meson(
            &dir,
            "meson.build",
            r#"project('p', 'c')
gen = generator('gen.py', output: 'gen.c')
if run_command('git', 'describe').returncode() == 0
  executable('a', 'a.c', gen.process('in.dat'))
endif
custom_target('ct', input: files(run_command('echo', 'x').stdout()), output: 'o',
              command: [find_program('cat'), '@INPUT@', '@OUTPUT@'])
"#,
        );
        let model = parse_meson(&path).unwrap();
        // `run_command` inside the `if` condition receiver chain.
        assert!(model
            .run_commands
            .iter()
            .any(|r| r.program == "git" && r.args == vec!["describe"]));
        // `run_command` nested inside `files(...)` arguments of a
        // statement-level `custom_target` call.
        assert!(model.run_commands.iter().any(|r| r.program == "echo"));
        // `gen.process(...)` still resolves to the declared outputs.
        let exe = model.targets.iter().find(|t| t.name == "a").unwrap();
        assert_eq!(exe.sources, vec!["a.c", "gen.c"]);
    }

    #[test]
    fn parses_repo_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/meson-sample/meson.build");
        let model = parse_meson(&path).unwrap();
        assert_eq!(model.project_name.as_deref(), Some("meson-sample"));
        assert_eq!(model.project_version.as_deref(), Some("0.1.0"));
        assert_eq!(model.languages, vec!["c"]);
        assert_eq!(
            model
                .default_options
                .get("warning_level")
                .map(String::as_str),
            Some("2")
        );

        let lib = model
            .targets
            .iter()
            .find(|t| t.name == "core")
            .expect("static_library target");
        assert_eq!(lib.kind, MesonTargetKind::StaticLibrary);
        assert_eq!(lib.sources, vec!["src/core.c"]);
        assert_eq!(lib.include_directories, vec!["include"]);
        assert_eq!(lib.dependencies, vec!["threads"]);
        assert!(lib.install);

        let exe = model
            .targets
            .iter()
            .find(|t| t.name == "demo")
            .expect("executable target");
        assert_eq!(exe.kind, MesonTargetKind::Executable);
        assert!(exe.install);

        // `if get_option('extra_tools')` is decidable: the option
        // defaults to false, so the branch is skipped.
        assert!(!model.targets.iter().any(|t| t.name == "tool"));

        // `subdir('sub')` recursion picks up the child target.
        let sub = model
            .targets
            .iter()
            .find(|t| t.name == "sub")
            .expect("subdir library target");
        assert_eq!(sub.kind, MesonTargetKind::Library);
        assert!(sub.file.ends_with("sub/meson.build"));

        assert_eq!(model.configure_outputs, vec!["config.h"]);
        assert_eq!(model.subdirs, vec!["sub"]);
        assert!(model.dependencies.contains(&"threads".to_string()));

        let opt = model
            .options
            .iter()
            .find(|o| o.name == "extra_tools")
            .expect("meson_options.txt option");
        assert_eq!(opt.kind, "boolean");
        assert_eq!(opt.value, "false");
    }

    // ----- hostile-input hardening (roadmap 4.4) -----

    #[test]
    fn deep_parenthesized_expression_is_bounded() {
        let src = format!(
            "x = {}1{}\n",
            "(".repeat(MAX_EXPR_DEPTH + 8),
            ")".repeat(MAX_EXPR_DEPTH + 8)
        );
        assert!(parse_str(&src).is_err());
    }

    #[test]
    fn deep_array_nesting_is_bounded() {
        let src = format!(
            "x = {}1{}\n",
            "[".repeat(MAX_EXPR_DEPTH + 8),
            "]".repeat(MAX_EXPR_DEPTH + 8)
        );
        assert!(parse_str(&src).is_err());
    }

    #[test]
    fn deep_dict_nesting_is_bounded() {
        let src = format!(
            "x = {}1{}\n",
            "{'k': ".repeat(MAX_EXPR_DEPTH + 8),
            "}".repeat(MAX_EXPR_DEPTH + 8)
        );
        assert!(parse_str(&src).is_err());
    }

    #[test]
    fn deep_call_nesting_is_bounded() {
        let src = format!(
            "x = {}1{}\n",
            "f(".repeat(MAX_EXPR_DEPTH + 8),
            ")".repeat(MAX_EXPR_DEPTH + 8)
        );
        assert!(parse_str(&src).is_err());
    }

    #[test]
    fn deep_unary_chain_is_bounded() {
        let src = format!("x = {}1\n", "-".repeat(MAX_EXPR_DEPTH + 8));
        assert!(parse_str(&src).is_err());
    }

    #[test]
    fn moderate_nesting_still_parses() {
        let src = format!("x = {}1{}\n", "(".repeat(32), ")".repeat(32));
        assert!(parse_str(&src).is_ok());
    }
}
