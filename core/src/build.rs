//! Build-model parsing: Makefile subset -> typed build model.
//!
//! This is the first increment of roadmap item 1.1's build-system parsing
//! deliverable, targeting the vertical-slice fixture's Makefile. It supports
//! a documented subset of GNU Make syntax:
//!
//! - Variable assignments: `=`, `:=`, `?=`, `+=`
//! - Target rules: `target: prereq1 prereq2` (one or more targets per rule)
//! - Recipes: tab-indented lines, with `\`-continuations joined
//! - `.PHONY` declarations
//! - `$(VAR)` / `${VAR}` expansion in prerequisites
//!
//! Deliberately unsupported (rejected with an error or ignored):
//! `include`/`-include`, pattern rules (`%`), order-only prerequisites (`|`),
//! target-specific variables, `$(shell ...)`/`$(wildcard ...)` functions,
//! and conditional directives (`ifeq`, `ifdef`, ...). Recipes are stored
//! raw; only prerequisites are expanded.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// How a Make variable's value is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// `VAR = value` — expanded lazily at use site.
    Recursive,
    /// `VAR := value` — expanded once at assignment.
    Simple,
    /// `VAR ?= value` — set only if not already defined.
    Conditional,
    /// `VAR += value` — appended to the previous value.
    Append,
}

/// A Make variable assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub flavor: Flavor,
}

/// A build target: outputs, prerequisites, and recipe.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BuildTarget {
    pub name: String,
    /// Raw prerequisite strings; expand via [`BuildModel::expand`].
    pub prerequisites: Vec<String>,
    /// Recipe lines with leading tabs stripped; stored unexpanded.
    pub recipe: Vec<String>,
    pub phony: bool,
}

/// A parsed Makefile: variables plus targets.
#[derive(Debug, Clone)]
pub struct BuildModel {
    /// Path of the Makefile this model was parsed from.
    pub makefile: PathBuf,
    /// Variables in assignment order is not preserved; use `BTreeMap` order.
    pub variables: BTreeMap<String, Variable>,
    /// Targets keyed by name.
    pub targets: BTreeMap<String, BuildTarget>,
}

/// Error type for Makefile parsing failures.
#[derive(Debug)]
pub enum ParseError {
    Io(io::Error),
    Unsupported(String),
    Malformed { line: usize, text: String },
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Io(e) => write!(f, "I/O error: {e}"),
            ParseError::Unsupported(what) => write!(f, "unsupported Makefile construct: {what}"),
            ParseError::Malformed { line, text } => {
                write!(f, "malformed Makefile line {line}: {text:?}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

impl From<io::Error> for ParseError {
    fn from(e: io::Error) -> Self {
        ParseError::Io(e)
    }
}

/// Parse a Makefile into a [`BuildModel`].
pub fn parse_makefile(path: &Path) -> Result<BuildModel, ParseError> {
    let text = fs::read_to_string(path)?;
    parse_makefile_str(path, &text)
}

/// Parse Makefile content already in memory (used by tests).
pub fn parse_makefile_str(path: &Path, text: &str) -> Result<BuildModel, ParseError> {
    let logical_lines = join_continuations(text);
    let mut model = BuildModel {
        makefile: path.to_path_buf(),
        variables: BTreeMap::new(),
        targets: BTreeMap::new(),
    };
    let mut phony: Vec<String> = Vec::new();
    let mut current_targets: Vec<String> = Vec::new();

    for (idx, raw) in logical_lines.iter().enumerate() {
        let line_no = idx + 1;
        // Recipe lines begin with a tab.
        if let Some(recipe) = raw.strip_prefix('\t') {
            if current_targets.is_empty() {
                return Err(ParseError::Malformed {
                    line: line_no,
                    text: raw.clone(),
                });
            }
            for name in &current_targets {
                model
                    .targets
                    .get_mut(name)
                    .expect("current target exists")
                    .recipe
                    .push(recipe.trim_end().to_string());
            }
            continue;
        }

        let uncommented = strip_comment(raw);
        let line = uncommented.trim();
        if line.is_empty() {
            continue;
        }
        current_targets.clear();

        if let Some(rest) = line.strip_prefix(".PHONY:") {
            phony.extend(
                rest.split_whitespace()
                    .map(|p| model.expand(p))
                    .filter(|p| !p.is_empty()),
            );
            continue;
        }
        if line.starts_with("include ") || line.starts_with("-include ") {
            return Err(ParseError::Unsupported(format!("line {line_no}: {line}")));
        }
        if line.starts_with("ifeq")
            || line.starts_with("ifneq")
            || line.starts_with("ifdef")
            || line.starts_with("ifndef")
            || line == "else"
            || line == "endif"
        {
            return Err(ParseError::Unsupported(format!("line {line_no}: {line}")));
        }

        if let Some(var) = parse_variable(line) {
            apply_variable(&mut model.variables, var);
            continue;
        }

        if let Some((targets, prereqs)) = parse_rule(line) {
            // GNU Make expands variable references in target names at parse
            // time, so `$(GEN_FILE): ...` defines a target named by the
            // variable's value.
            let names: Vec<String> = targets.iter().map(|t| model.expand(t)).collect();
            for name in &names {
                if name.contains('%') {
                    return Err(ParseError::Unsupported(format!(
                        "line {line_no}: pattern rule {name}"
                    )));
                }
                model
                    .targets
                    .entry(name.clone())
                    .or_insert_with(|| BuildTarget {
                        name: name.clone(),
                        ..Default::default()
                    })
                    .prerequisites
                    .extend(prereqs.iter().cloned());
            }
            current_targets = names;
            continue;
        }

        return Err(ParseError::Malformed {
            line: line_no,
            text: raw.clone(),
        });
    }

    for name in phony {
        if let Some(t) = model.targets.get_mut(&name) {
            t.phony = true;
        }
    }
    Ok(model)
}

impl BuildModel {
    /// Expand `$(VAR)` and `${VAR}` references in `text`.
    ///
    /// Undefined variables expand to the empty string, matching GNU Make's
    /// behavior for simple uses. Expansion recurses into variable values up
    /// to a fixed depth to bound pathological inputs.
    pub fn expand(&self, text: &str) -> String {
        self.expand_with(text, &BTreeMap::new())
    }

    /// Expand `text` with additional variable overrides applied on top of the
    /// parsed variables. Overrides model command-line variable settings such
    /// as `make PROFILE=debug` and take precedence over file assignments.
    pub fn expand_with(&self, text: &str, overrides: &BTreeMap<String, String>) -> String {
        expand_inner(text, &|name| self.effective_value(name, overrides), 0)
    }

    /// The effective (expanded) value of a variable, honoring `?=` semantics
    /// and command-line overrides.
    pub fn effective_value(&self, name: &str, overrides: &BTreeMap<String, String>) -> String {
        if let Some(v) = overrides.get(name) {
            return v.clone();
        }
        match self.variables.get(name) {
            Some(var) => expand_inner(&var.value, &|n| self.effective_value(n, overrides), 0),
            None => String::new(),
        }
    }

    /// Prerequisites of a target with variables expanded.
    pub fn expanded_prerequisites(
        &self,
        target: &str,
        overrides: &BTreeMap<String, String>,
    ) -> Vec<String> {
        self.targets
            .get(target)
            .map(|t| {
                t.prerequisites
                    .iter()
                    .map(|p| self.expand_with(p, overrides))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn expand_inner(text: &str, lookup: &dyn Fn(&str) -> String, depth: usize) -> String {
    if depth > 16 {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek() {
            Some('(') | Some('{') => {
                let close = if chars.next() == Some('(') { ')' } else { '}' };
                let mut name = String::new();
                let mut found = false;
                for c in chars.by_ref() {
                    if c == close {
                        found = true;
                        break;
                    }
                    name.push(c);
                }
                if found {
                    // Make functions like `$(shell cmd)` are unsupported;
                    // anything containing whitespace is treated as a function
                    // call and expands to empty rather than leaking garbage.
                    let value = if name.chars().any(char::is_whitespace) {
                        String::new()
                    } else {
                        lookup(&name)
                    };
                    out.push_str(&expand_inner(&value, lookup, depth + 1));
                } else {
                    out.push('$');
                    out.push_str(&name);
                }
            }
            Some('$') => {
                chars.next();
                out.push('$');
            }
            _ => out.push('$'),
        }
    }
    out
}

/// Remove `#` comments from a non-recipe line. `\#` is preserved as `#`.
fn strip_comment(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '#' {
            break;
        } else {
            out.push(c);
        }
    }
    if escaped {
        out.push('\\');
    }
    out
}

/// Join lines ending in an unescaped `\` into single logical lines.
fn join_continuations(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut pending = String::new();
    for raw in text.lines() {
        let continued = raw.ends_with('\\') && !raw.ends_with("\\\\");
        if continued {
            pending.push_str(&raw[..raw.len() - 1]);
            pending.push(' ');
        } else {
            pending.push_str(raw);
            lines.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        lines.push(pending);
    }
    lines
}

/// Parse a variable assignment line. Returns `None` if the line is not an
/// assignment.
fn parse_variable(line: &str) -> Option<Variable> {
    // Operators ordered longest-first so `:=` wins over `=`.
    for (op, flavor) in [
        (":=", Flavor::Simple),
        ("?=", Flavor::Conditional),
        ("+=", Flavor::Append),
        ("=", Flavor::Recursive),
    ] {
        if let Some(eq_pos) = find_assignment_op(line, op) {
            let name = line[..eq_pos].trim();
            if !is_valid_var_name(name) {
                return None;
            }
            let value = line[eq_pos + op.len()..].trim().to_string();
            return Some(Variable {
                name: name.to_string(),
                value,
                flavor,
            });
        }
    }
    None
}

/// Find `op` acting as an assignment operator: the text before it must be a
/// plausible variable name followed by optional whitespace.
fn find_assignment_op(line: &str, op: &str) -> Option<usize> {
    let pos = line.find(op)?;
    if is_valid_var_name(line[..pos].trim_end()) {
        Some(pos)
    } else {
        None
    }
}

fn is_valid_var_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

fn apply_variable(vars: &mut BTreeMap<String, Variable>, var: Variable) {
    match var.flavor {
        Flavor::Append => {
            if let Some(existing) = vars.get_mut(&var.name) {
                if !existing.value.is_empty() && !var.value.is_empty() {
                    existing.value.push(' ');
                }
                existing.value.push_str(&var.value);
            } else {
                vars.insert(
                    var.name.clone(),
                    Variable {
                        name: var.name,
                        value: var.value,
                        flavor: Flavor::Recursive,
                    },
                );
            }
        }
        Flavor::Conditional => {
            // `?=` sets only if undefined; command-line overrides are handled
            // at expansion time, so treat it as a normal assignment here.
            vars.entry(var.name.clone()).or_insert(var);
        }
        _ => {
            vars.insert(var.name.clone(), var);
        }
    }
}

/// Parse a `target: prereqs` rule. Returns target names and raw prereq
/// strings. Returns `None` for non-rule lines.
fn parse_rule(line: &str) -> Option<(Vec<String>, Vec<String>)> {
    let colon = line.find(':')?;
    let targets = line[..colon].trim();
    // Other dot-targets (.DELETE_ON_ERROR, etc.) are special rules we don't
    // model; .PHONY was already handled by the caller.
    if targets.is_empty() || targets.split_whitespace().any(|t| t.starts_with('.')) {
        return None;
    }
    let prereqs = line[colon + 1..]
        .split('|')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    Some((
        targets.split_whitespace().map(str::to_string).collect(),
        prereqs,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> BuildModel {
        parse_makefile_str(Path::new("Makefile"), text).unwrap()
    }

    #[test]
    fn parses_variables_and_targets() {
        let m = parse(
            "BUILD := build\n\
             PROFILE ?= release\n\
             NAME = world\n\
             .PHONY: all\n\
             all: build\n\
             \t@echo hi\n\
             build: $(BUILD)/out.txt\n",
        );
        assert_eq!(m.variables["BUILD"].flavor, Flavor::Simple);
        assert_eq!(m.variables["PROFILE"].flavor, Flavor::Conditional);
        assert!(m.targets["all"].phony);
        assert_eq!(m.targets["all"].recipe, vec!["@echo hi"]);
        assert_eq!(
            m.expanded_prerequisites("build", &BTreeMap::new()),
            vec!["build/out.txt"]
        );
    }

    #[test]
    fn conditional_assignment_keeps_first_value() {
        let m = parse("A ?= one\nA ?= two\n");
        assert_eq!(m.effective_value("A", &BTreeMap::new()), "one");
    }

    #[test]
    fn append_combines_values() {
        let m = parse("FLAGS = -O2\nFLAGS += -g\n");
        assert_eq!(m.effective_value("FLAGS", &BTreeMap::new()), "-O2 -g");
    }

    #[test]
    fn overrides_beat_file_assignments() {
        let m = parse("PROFILE ?= release\nTARGET: x\n\tx\n");
        let mut o = BTreeMap::new();
        o.insert("PROFILE".to_string(), "debug".to_string());
        assert_eq!(m.effective_value("PROFILE", &o), "debug");
    }

    #[test]
    fn expands_nested_variables() {
        let m = parse("A = $(B)/sub\nB = base\nT: $(A)\n");
        assert_eq!(
            m.expanded_prerequisites("T", &BTreeMap::new()),
            vec!["base/sub"]
        );
    }

    #[test]
    fn joins_backslash_continuations() {
        let m = parse("T: a \\\n\tb\n\trecipe\n");
        assert_eq!(m.targets["T"].prerequisites, vec!["a", "b"]);
    }

    #[test]
    fn rejects_unsupported_constructs() {
        assert!(matches!(
            parse_makefile_str(Path::new("M"), "include other.mk\n"),
            Err(ParseError::Unsupported(_))
        ));
        assert!(matches!(
            parse_makefile_str(Path::new("M"), "ifeq (a,b)\nendif\n"),
            Err(ParseError::Unsupported(_))
        ));
    }

    #[test]
    fn parses_fixture_makefile() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/vertical-slice/Makefile");
        let m = parse_makefile(&fixture).unwrap();
        assert!(m.targets.contains_key("app/src/gen.rs"));
        assert!(m.targets.contains_key("build"));
        assert!(m.targets["all"].phony);
        // `codegen` depends on the generated file target.
        assert_eq!(
            m.expanded_prerequisites("codegen", &BTreeMap::new()),
            vec!["app/src/gen.rs"]
        );
        // PROFILE default and override both work.
        assert_eq!(m.effective_value("PROFILE", &BTreeMap::new()), "release");
        let mut o = BTreeMap::new();
        o.insert("PROFILE".to_string(), "debug".to_string());
        assert_eq!(m.effective_value("PROFILE", &o), "debug");
    }
}
