//! Build-model parsing: Makefile subset -> typed build model.
//!
//! This module is the Makefile parser — the first increment of roadmap
//! item 1.1's build-system parsing deliverable, targeting the
//! vertical-slice fixture's Makefile. Sibling modules parse other build
//! systems into their own models: [`cargo`] (Cargo.toml), [`cmake`]
//! (CMakeLists.txt), [`meson`] (meson.build), [`package_json`]
//! (package.json), and [`compile_commands`] (compile_commands.json).
//!
//! The Makefile subset supports a documented subset of GNU Make syntax:
//!
//! - Variable assignments: `=`, `:=`, `?=`, `+=`
//! - Target rules: `target: prereq1 prereq2` (one or more targets per rule)
//! - Recipes: tab-indented lines, with `\`-continuations joined
//! - `.PHONY` declarations
//! - `$(VAR)` / `${VAR}` expansion in prerequisites
//!
//! - `include`/`-include`/`sinclude` directives: included files are
//!   processed as textual insertion at the include point (variables
//!   defined so far expand the file list; paths resolve relative to
//!   the including file's directory). Missing files error for
//!   `include` and are skipped for `-include`/`sinclude`; recursive
//!   includes are skipped via an in-progress path stack.
//!
//! - Conditional directives `ifeq`/`ifneq` (parenthesized or
//!   comma-separated, `$(VAR)`-expanded before comparison) and
//!   `ifdef`/`ifndef` select the taken `else`/`endif` arm at parse
//!   time; nested conditionals and unclosed `if`s are handled
//!   (unclosed runs to EOF).
//!
//! - Order-only prerequisites (`target: normal | order-only`) are
//!   recorded separately on [`BuildTarget::order_only_prerequisites`].
//!
//! Pattern rules with a single `%` stem (`%.o: %.c`) are recorded on
//! [`BuildModel::pattern_rules`]; [`BuildModel::expanded_prerequisites`]
//! falls back to the first matching pattern rule for targets with no
//! explicit rule, substituting the stem into prerequisite patterns.
//!
//! - `$(wildcard ...)` expands against the filesystem under the
//!   Makefile's directory during variable expansion (glob patterns
//!   `*`/`?`/`[...]`/`**`, sorted `/`-separated relative paths;
//!   `..`/absolute patterns unmodeled). `$(shell ...)` and other
//!   Make functions remain unsupported (expand to empty).
//!
//! - Target-specific variables (`target: VAR = value`, including
//!   `:=`/`+=`/`?=`) are recorded on
//!   [`BuildTarget::variables`] and override globals when expanding
//!   that target's prerequisites; `+=` appends to the effective
//!   global value. Pattern-rule targets cannot carry them (dropped).
//!
//! Deliberately unsupported (rejected with an error or ignored):
//! multi-`%` patterns. Recipes are stored raw; only prerequisites
//! are expanded.

pub mod cargo;
pub mod cmake;
pub mod cmake_presets;
pub mod compile_commands;
pub mod gradle;
pub mod maven;
pub mod meson;
pub mod package_json;
pub mod project;
pub mod tsconfig;

/// Maximum `include()`/`add_subdirectory()`/Makefile-`include`
/// recursion depth (roadmap 4.4 input hardening): a chain of
/// distinct files could otherwise recurse without bound and
/// overflow the stack on hostile input.
pub(crate) const MAX_INCLUDE_DEPTH: usize = 64;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::graph::Graph;
use serde::Serialize;

/// How a Make variable's value is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub flavor: Flavor,
}

/// A build target: outputs, prerequisites, and recipe.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct BuildTarget {
    pub name: String,
    /// Raw prerequisite strings; expand via [`BuildModel::expand`].
    pub prerequisites: Vec<String>,
    /// Order-only prerequisites (after `|` in the rule): needed for
    /// the build to proceed but changes do not trigger a rebuild.
    /// Raw strings like `prerequisites`.
    pub order_only_prerequisites: Vec<String>,
    /// Target-specific variable assignments (`target: VAR = value`),
    /// applied via [`apply_variable`] semantics. These override global
    /// variables when expanding this target's prerequisites.
    pub variables: BTreeMap<String, Variable>,
    /// Recipe lines with leading tabs stripped; stored unexpanded.
    pub recipe: Vec<String>,
    pub phony: bool,
}

/// Metadata for a generated artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeneratedArtifact {
    /// Path of the generated file (relative to the Makefile directory).
    pub output_path: PathBuf,
    /// Generator command or tool that produced this artifact.
    pub generator: String,
    /// Input files used in generation (relative to the Makefile directory).
    pub inputs: Vec<PathBuf>,
    /// Configuration variables that affected generation.
    pub config_vars: Vec<String>,
    /// Range mappings from generated locations back to source locations.
    /// For simple line-based generators, each mapping is (output_line, input_file, input_line).
    pub range_mappings: Vec<(usize, PathBuf, usize)>,
}

/// A pattern rule (`%.o: %.c`): targets and prerequisites contain a
/// single `%` stem wildcard. When [`BuildModel::expanded_prerequisites`]
/// is asked about a target with no explicit rule, the first pattern
/// rule whose target pattern matches (longest stem is not modeled —
/// file order wins, matching GNU Make's first-match approximation for
/// our subset) supplies substituted prerequisites.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct BuildPatternRule {
    /// Target pattern containing exactly one `%`, e.g. `%.o`.
    pub target_pattern: String,
    /// Prerequisite patterns; `%` substitutes the matched stem, and
    /// entries without `%` are static prerequisites.
    pub prerequisites: Vec<String>,
    /// Order-only prerequisite patterns, same substitution rules.
    pub order_only_prerequisites: Vec<String>,
    /// Recipe lines with leading tabs stripped; stored unexpanded.
    pub recipe: Vec<String>,
}

/// A parsed Makefile: variables plus targets.
#[derive(Debug, Clone, Serialize)]
pub struct BuildModel {
    /// Path of the Makefile this model was parsed from.
    pub makefile: PathBuf,
    /// Variables in assignment order is not preserved; use `BTreeMap` order.
    pub variables: BTreeMap<String, Variable>,
    /// Targets keyed by name.
    pub targets: BTreeMap<String, BuildTarget>,
    /// Pattern rules (`%`) in file order.
    pub pattern_rules: Vec<BuildPatternRule>,
    /// Generated artifacts identified from build recipes.
    pub generated_artifacts: Vec<GeneratedArtifact>,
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

/// Parser state shared across `include`d files (GNU Make treats
/// includes as textual insertion at the include point).
struct MakefileParser {
    model: BuildModel,
    phony: Vec<String>,
    /// Targets of the rule currently collecting recipe lines.
    current_targets: Vec<String>,
    /// Indices into `model.pattern_rules` of pattern rules currently
    /// collecting recipe lines.
    current_pattern_rules: Vec<usize>,
    /// Canonical paths of files on the current include stack —
    /// recursion guard (diamond includes re-process, matching GNU
    /// Make's textual-inclusion semantics).
    include_stack: Vec<PathBuf>,
}

impl MakefileParser {
    /// Process the logical lines of one Makefile fragment.
    /// `dir` is the directory `include` paths resolve against.
    fn process_lines(&mut self, dir: &Path, logical_lines: &[String]) -> Result<(), ParseError> {
        let mut idx = 0usize;
        while idx < logical_lines.len() {
            let raw = &logical_lines[idx];
            let line_no = idx + 1;
            // Recipe lines begin with a tab.
            if let Some(recipe) = raw.strip_prefix('\t') {
                if self.current_targets.is_empty() && self.current_pattern_rules.is_empty() {
                    return Err(ParseError::Malformed {
                        line: line_no,
                        text: raw.clone(),
                    });
                }
                for name in &self.current_targets {
                    self.model
                        .targets
                        .get_mut(name)
                        .expect("current target exists")
                        .recipe
                        .push(recipe.trim_end().to_string());
                }
                for idx in &self.current_pattern_rules {
                    self.model.pattern_rules[*idx]
                        .recipe
                        .push(recipe.trim_end().to_string());
                }
                idx += 1;
                continue;
            }

            let uncommented = strip_comment(raw);
            let line = uncommented.trim();
            if line.is_empty() {
                idx += 1;
                continue;
            }
            self.current_targets.clear();
            self.current_pattern_rules.clear();

            if let Some(rest) = line.strip_prefix(".PHONY:") {
                self.phony.extend(
                    rest.split_whitespace()
                        .map(|p| self.model.expand(p))
                        .filter(|p| !p.is_empty()),
                );
                idx += 1;
                continue;
            }
            if let Some(rest) = line
                .strip_prefix("include ")
                .or_else(|| line.strip_prefix("-include "))
                .or_else(|| line.strip_prefix("sinclude "))
            {
                let optional = !line.starts_with("include ");
                self.process_include(dir, rest, optional)?;
                idx += 1;
                continue;
            }
            if make_conditional(line).is_some() {
                let (arm, next) = self.select_if_arm(logical_lines, idx)?;
                self.process_lines(dir, &logical_lines[arm])?;
                idx = next;
                continue;
            }
            if line == "else" || line == "endif" {
                return Err(ParseError::Malformed {
                    line: line_no,
                    text: raw.clone(),
                });
            }

            if let Some(var) = parse_variable(line) {
                apply_variable(&mut self.model.variables, var);
                idx += 1;
                continue;
            }

            if let Some((targets, prereqs, order_only)) = parse_rule(line) {
                // GNU Make expands variable references in target names at parse
                // time, so `$(GEN_FILE): ...` defines a target named by the
                // variable's value.
                let names: Vec<String> = targets.iter().map(|t| self.model.expand(t)).collect();
                let mut explicit = Vec::new();
                let mut patterns = Vec::new();
                for name in &names {
                    if name.contains('%') {
                        if name.matches('%').count() > 1 {
                            return Err(ParseError::Unsupported(format!(
                                "line {line_no}: multi-% pattern rule {name}"
                            )));
                        }
                        self.model.pattern_rules.push(BuildPatternRule {
                            target_pattern: name.clone(),
                            prerequisites: prereqs.clone(),
                            order_only_prerequisites: order_only.clone(),
                            recipe: Vec::new(),
                        });
                        patterns.push(self.model.pattern_rules.len() - 1);
                    } else {
                        explicit.push(name.clone());
                    }
                }
                // A prerequisite side that is entirely a variable
                // assignment (`target: VAR = value`, `VAR:=x`, `+=`,
                // `?=`) is a target-specific variable, not prerequisites
                // (GNU Make semantics). Order-only prerequisites mixed
                // with an assignment are treated as normal prereqs.
                let target_var = if order_only.is_empty() {
                    parse_variable(&prereqs.join(" "))
                } else {
                    None
                };
                for name in &explicit {
                    let entry =
                        self.model
                            .targets
                            .entry(name.clone())
                            .or_insert_with(|| BuildTarget {
                                name: name.clone(),
                                ..Default::default()
                            });
                    if let Some(var) = &target_var {
                        apply_target_variable(&mut entry.variables, var.clone());
                    } else {
                        entry.prerequisites.extend(prereqs.iter().cloned());
                        entry
                            .order_only_prerequisites
                            .extend(order_only.iter().cloned());
                    }
                }
                // Pattern-rule targets cannot carry target-specific
                // variables in this model; the assignment is dropped
                // for `%` names (documented approximation).
                self.current_targets = explicit;
                self.current_pattern_rules = patterns;
                idx += 1;
                continue;
            }

            return Err(ParseError::Malformed {
                line: line_no,
                text: raw.clone(),
            });
        }
        Ok(())
    }

    /// Process an `include`/`-include`/`sinclude` directive: expand the
    /// file list with variables defined so far, resolve each entry
    /// relative to `dir`, and process existing files recursively.
    /// Missing files are an error for `include` and skipped for
    /// `-include`/`sinclude` (GNU Make semantics).
    fn process_include(
        &mut self,
        dir: &Path,
        rest: &str,
        optional: bool,
    ) -> Result<(), ParseError> {
        for name in self.model.expand(rest).split_whitespace() {
            let path = dir.join(name);
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            if !path.is_file() {
                if !optional {
                    return Err(ParseError::Io(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("included Makefile not found: {}", path.display()),
                    )));
                }
                continue;
            }
            if self.include_stack.contains(&canonical) {
                // Recursive include — skip rather than loop forever.
                continue;
            }
            if self.include_stack.len() >= MAX_INCLUDE_DEPTH {
                return Err(ParseError::Unsupported(
                    "include depth limit exceeded".to_string(),
                ));
            }
            let text = fs::read_to_string(&path)?;
            let lines = join_continuations(&text);
            self.include_stack.push(canonical);
            let child_dir = path.parent().unwrap_or(dir).to_path_buf();
            let result = self.process_lines(&child_dir, &lines);
            self.include_stack.pop();
            result?;
        }
        Ok(())
    }

    /// Select the taken arm of an `if`/`else`/`endif` chain starting
    /// at `logical_lines[if_idx]`. Returns `(arm_range, next_idx)` —
    /// the winning arm's line range and the index just past `endif`
    /// (or `logical_lines.len()` when unclosed).
    fn select_if_arm(
        &self,
        logical_lines: &[String],
        if_idx: usize,
    ) -> Result<(std::ops::Range<usize>, usize), ParseError> {
        // Arms as (condition line index or None for `else`, start, end).
        let mut arms: Vec<(Option<usize>, usize, usize)> =
            vec![(Some(if_idx), if_idx + 1, if_idx + 1)];
        let mut depth = 0usize;
        let mut j = if_idx + 1;
        while j <= logical_lines.len() {
            if j == logical_lines.len() {
                // Unclosed `if` — last arm runs to EOF.
                let last = arms.last_mut().unwrap();
                last.2 = j;
                break;
            }
            // Skip recipe lines (leading tab) — their text is literal.
            if logical_lines[j].starts_with('\t') {
                j += 1;
                continue;
            }
            let uncommented = strip_comment(&logical_lines[j]);
            let line = uncommented.trim();
            if make_conditional(line).is_some() {
                depth += 1;
            } else if line == "endif" {
                if depth == 0 {
                    let last = arms.last_mut().unwrap();
                    last.2 = j;
                    break;
                }
                depth -= 1;
            } else if line == "else" && depth == 0 {
                if arms.last().unwrap().0.is_none() {
                    return Err(ParseError::Malformed {
                        line: j + 1,
                        text: logical_lines[j].clone(),
                    });
                }
                let last = arms.last_mut().unwrap();
                last.2 = j;
                arms.push((None, j + 1, j + 1));
            }
            j += 1;
        }
        let end_idx = if j < logical_lines.len() { j + 1 } else { j };
        // Pick the first arm whose condition holds (`else` always).
        for (cond_idx, start, end) in &arms {
            let taken = match cond_idx {
                None => true,
                Some(ci) => {
                    let uncommented = strip_comment(&logical_lines[*ci]);
                    let c = make_conditional(uncommented.trim()).expect("arm condition line");
                    self.eval_make_cond(c).unwrap_or(true)
                }
            };
            if taken {
                return Ok((*start..*end, end_idx));
            }
        }
        // No arm taken (false `if`, no `else`) — empty range.
        Ok((arms.last().unwrap().1..arms.last().unwrap().1, end_idx))
    }

    /// Evaluate an `ifeq`/`ifneq`/`ifdef`/`ifndef` condition against
    /// variables defined so far. `None` for unrecognized forms.
    fn eval_make_cond(&self, cond: MakeCond) -> Option<bool> {
        let is_eq = matches!(cond, MakeCond::Eq(..));
        match cond {
            MakeCond::IfDef(name) => Some(self.model.variables.contains_key(&name)),
            MakeCond::IfNDef(name) => Some(!self.model.variables.contains_key(&name)),
            MakeCond::Eq(a, b) | MakeCond::Neq(a, b) => {
                let lhs = self.model.expand(&a);
                let rhs = self.model.expand(&b);
                Some(if is_eq { lhs == rhs } else { lhs != rhs })
            }
        }
    }
}

/// A Makefile conditional directive parsed from a line.
#[derive(Debug, Clone)]
enum MakeCond {
    /// `ifdef NAME`
    IfDef(String),
    /// `ifndef NAME`
    IfNDef(String),
    /// `ifeq (a,b)` / `ifeq a,b`
    Eq(String, String),
    /// `ifneq (a,b)` / `ifneq a,b`
    Neq(String, String),
}

/// Parse a conditional directive line (`ifeq`/`ifneq`/`ifdef`/`ifndef`).
/// Returns `None` for non-conditional lines.
fn make_conditional(line: &str) -> Option<MakeCond> {
    // The directive word must be followed by whitespace (or `(` for
    // `ifeq`/`ifneq`) so target/variable names like `ifeqfoo` don't
    // misfire.
    let (kind, rest) = ["ifeq", "ifneq", "ifdef", "ifndef"].iter().find_map(|d| {
        line.strip_prefix(d).and_then(|r| {
            if r.starts_with(char::is_whitespace) || r.starts_with('(') {
                Some((*d, r))
            } else {
                None
            }
        })
    })?;
    let rest = rest.trim();
    match kind {
        "ifdef" | "ifndef" => {
            let name = rest.split_whitespace().next()?.to_string();
            Some(if kind == "ifdef" {
                MakeCond::IfDef(name)
            } else {
                MakeCond::IfNDef(name)
            })
        }
        _ => {
            // `ifeq (a,b)`, `ifeq a,b`, or `ifeq "a" "b"`.
            let inner =
                if let Some(stripped) = rest.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                    stripped.to_string()
                } else {
                    rest.to_string()
                };
            let (a, b) = if let Some((a, b)) = inner.split_once(',') {
                (a.trim().to_string(), b.trim().to_string())
            } else {
                let mut parts = inner.split_whitespace();
                (parts.next()?.to_string(), parts.next()?.to_string())
            };
            let unquote = |s: &str| s.trim().trim_matches('"').trim_matches('\'').to_string();
            let (a, b) = (unquote(&a), unquote(&b));
            Some(if kind == "ifeq" {
                MakeCond::Eq(a, b)
            } else {
                MakeCond::Neq(a, b)
            })
        }
    }
}

/// Parse Makefile content already in memory (used by tests).
/// `include` directives resolve relative to `path`'s directory and
/// read real files from disk.
pub fn parse_makefile_str(path: &Path, text: &str) -> Result<BuildModel, ParseError> {
    let logical_lines = join_continuations(text);
    let model = BuildModel {
        makefile: path.to_path_buf(),
        variables: BTreeMap::new(),
        targets: BTreeMap::new(),
        pattern_rules: Vec::new(),
        generated_artifacts: Vec::new(),
    };
    let dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut parser = MakefileParser {
        model,
        phony: Vec::new(),
        current_targets: Vec::new(),
        current_pattern_rules: Vec::new(),
        include_stack: vec![path.canonicalize().unwrap_or_else(|_| path.to_path_buf())],
    };
    parser.process_lines(&dir, &logical_lines)?;

    for name in &parser.phony {
        if let Some(t) = parser.model.targets.get_mut(name) {
            t.phony = true;
        }
    }

    // Detect generated artifacts from recipes.
    parser.model.detect_generated_artifacts();

    Ok(parser.model)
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
        let dir = self.makefile_dir();
        expand_inner(
            text,
            &|name| self.effective_value(name, overrides),
            &|arg| wildcard_expand(&dir, arg),
            0,
        )
    }

    /// The effective (expanded) value of a variable, honoring `?=` semantics
    /// and command-line overrides.
    pub fn effective_value(&self, name: &str, overrides: &BTreeMap<String, String>) -> String {
        if let Some(v) = overrides.get(name) {
            return v.clone();
        }
        match self.variables.get(name) {
            Some(var) => {
                let dir = self.makefile_dir();
                expand_inner(
                    &var.value,
                    &|n| self.effective_value(n, overrides),
                    &|arg| wildcard_expand(&dir, arg),
                    0,
                )
            }
            None => String::new(),
        }
    }

    /// Expand `text` in the context of `target`: target-specific
    /// variable assignments on the target override globals (command-line
    /// overrides still win). Used for prerequisite expansion.
    fn expand_for_target(
        &self,
        target: &str,
        text: &str,
        overrides: &BTreeMap<String, String>,
    ) -> String {
        let dir = self.makefile_dir();
        expand_inner(
            text,
            &|name| self.effective_value_for(Some(target), name, overrides),
            &|arg| wildcard_expand(&dir, arg),
            0,
        )
    }

    /// Effective value of `name` for `target`'s context: command-line
    /// overrides, then target-specific variables, then globals.
    fn effective_value_for(
        &self,
        target: Option<&str>,
        name: &str,
        overrides: &BTreeMap<String, String>,
    ) -> String {
        if let Some(v) = overrides.get(name) {
            return v.clone();
        }
        if let Some(var) = target
            .and_then(|n| self.targets.get(n))
            .and_then(|t| t.variables.get(name))
        {
            let dir = self.makefile_dir();
            let expand_val = |v: &str| {
                expand_inner(
                    v,
                    &|n| self.effective_value_for(target, n, overrides),
                    &|arg| wildcard_expand(&dir, arg),
                    0,
                )
            };
            // `+=` on a target-specific var appends to the effective
            // (global) value when no earlier target assignment exists.
            if var.flavor == Flavor::Append {
                let base = self.effective_value(name, overrides);
                let extra = expand_val(&var.value);
                return if base.is_empty() {
                    extra
                } else if extra.is_empty() {
                    base
                } else {
                    format!("{base} {extra}")
                };
            }
            return expand_val(&var.value);
        }
        self.effective_value(name, overrides)
    }

    /// Directory that `$(wildcard ...)` patterns resolve against —
    /// the Makefile's parent directory (or `.` for bare names).
    fn makefile_dir(&self) -> PathBuf {
        self.makefile
            .parent()
            .map(Path::to_path_buf)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Prerequisites of a target with variables expanded.
    ///
    /// For targets with no explicit rule, the first matching pattern
    /// rule (file order) supplies prerequisites with the `%` stem
    /// substituted. See [`BuildModel::pattern_match`].
    pub fn expanded_prerequisites(
        &self,
        target: &str,
        overrides: &BTreeMap<String, String>,
    ) -> Vec<String> {
        match self.targets.get(target) {
            Some(t) => t
                .prerequisites
                .iter()
                .map(|p| self.expand_for_target(target, p, overrides))
                .collect(),
            None => self
                .pattern_match(target)
                .map(|(stem, rule)| {
                    rule.prerequisites
                        .iter()
                        .map(|p| self.expand_with(&subst_stem(p, &stem), overrides))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Match `target` against `pattern_rules`, returning the matched
    /// stem and rule reference. A pattern `pre%post` matches a name
    /// starting with `pre` and ending with `post`; the stem is the
    /// middle portion. First match in file order wins.
    pub fn pattern_match(&self, target: &str) -> Option<(String, &BuildPatternRule)> {
        self.pattern_rules.iter().find_map(|rule| {
            let (pre, post) = rule.target_pattern.split_once('%')?;
            if post.contains('%') {
                return None;
            }
            if target.starts_with(pre)
                && target.ends_with(post)
                && target.len() >= pre.len() + post.len()
            {
                let stem = &target[pre.len()..target.len() - post.len()];
                Some((stem.to_string(), rule))
            } else {
                None
            }
        })
    }

    /// Extract a dependency graph from the build model.
    ///
    /// Nodes are target names, and edges represent the "depends on"
    /// relationship (target depends on its prerequisites).
    pub fn dependency_graph(&self, overrides: &BTreeMap<String, String>) -> Graph {
        let mut graph = Graph::new();

        for target in self.targets.keys() {
            graph.add_node(target.clone());
        }

        for target in self.targets.keys() {
            let prereqs = self.expanded_prerequisites(target, overrides);
            for prereq in prereqs {
                // Only add edges if the prerequisite is also a target in the graph.
                if self.targets.contains_key(&prereq) {
                    graph.add_edge(target.clone(), prereq);
                }
            }
        }

        graph
    }

    /// Detect generated artifacts by analyzing build recipes.
    ///
    /// This is a simple heuristic implementation for the vertical slice.
    /// It detects output redirection patterns (`> $@`) and treats targets
    /// with such recipes as generated artifacts.
    fn detect_generated_artifacts(&mut self) {
        let _makefile_dir = self.makefile.parent().unwrap_or(Path::new("."));

        for target in self.targets.values() {
            // Skip phony targets and targets without recipes.
            if target.phony || target.recipe.is_empty() {
                continue;
            }

            // Look for output redirection to $@ in the recipe.
            let has_output_redirect = target
                .recipe
                .iter()
                .any(|line| line.contains("> $@") || line.contains(">$@"));

            if !has_output_redirect {
                continue;
            }

            // Extract generator from the recipe line that has output redirection.
            let generator = target
                .recipe
                .iter()
                .find(|line| line.contains("> $@") || line.contains(">$@"))
                .and_then(|line| {
                    // Remove leading @ if present
                    let line = line.strip_prefix('@').unwrap_or(line);
                    // Extract the command before the redirection
                    line.split('>').next().map(|cmd| {
                        // For chained commands (cmd1; cmd2 > file), get the last command
                        let parts: Vec<&str> = cmd.split(';').collect();
                        let last_cmd = parts.last().unwrap_or(&cmd);
                        // Get the first word of the last command
                        last_cmd.split_whitespace().next().unwrap_or("unknown")
                    })
                })
                .unwrap_or("unknown")
                .to_string();

            // Use expanded prerequisites as inputs.
            let inputs: Vec<PathBuf> = target
                .prerequisites
                .iter()
                .map(|p| PathBuf::from(self.expand(p)))
                .collect();

            // Detect configuration variables used in the recipe.
            let config_vars: Vec<String> = target
                .recipe
                .iter()
                .flat_map(|line| extract_variable_references(line))
                .collect();

            // For simple line-based generators (like sed), create line mappings.
            // This is a placeholder; real implementation would need to parse
            // the specific generator and maybe run it to get accurate mappings.
            let range_mappings = if generator == "sed" {
                // Assume line-to-line mapping for sed substitution.
                // Try to read the input file to create accurate mappings.
                create_line_based_mappings(&inputs, &target.name, _makefile_dir)
            } else {
                Vec::new()
            };

            self.generated_artifacts.push(GeneratedArtifact {
                output_path: PathBuf::from(&target.name),
                generator,
                inputs,
                config_vars,
                range_mappings,
            });
        }
    }
}

/// Extract variable references like `$(VAR)` or `${VAR}` from a string.
fn extract_variable_references(text: &str) -> Vec<String> {
    let mut vars = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '$' {
            match chars.peek() {
                Some('(') => {
                    chars.next();
                    let mut name = String::new();
                    for c in chars.by_ref() {
                        if c == ')' {
                            if !name.is_empty() && !name.contains(char::is_whitespace) {
                                vars.push(name);
                            }
                            break;
                        }
                        name.push(c);
                    }
                }
                Some('{') => {
                    chars.next();
                    let mut name = String::new();
                    for c in chars.by_ref() {
                        if c == '}' {
                            if !name.is_empty() && !name.contains(char::is_whitespace) {
                                vars.push(name);
                            }
                            break;
                        }
                        name.push(c);
                    }
                }
                _ => {}
            }
        }
    }
    vars
}

/// Create line-based range mappings for simple generators.
/// Assumes each output line maps to the corresponding line in the first input.
fn create_line_based_mappings(
    inputs: &[PathBuf],
    _output: &str,
    makefile_dir: &Path,
) -> Vec<(usize, PathBuf, usize)> {
    let mut mappings = Vec::new();

    // For now, we create mappings based on the input file only.
    // A complete implementation would:
    // 1. Read the input file to count lines
    // 2. Read the output file to count lines
    // 3. Map lines based on the generator's behavior
    // Since the output may not exist yet at parse time, we use the input.

    if let Some(first_input) = inputs.first() {
        let input_path = makefile_dir.join(first_input);
        if let Ok(text) = fs::read_to_string(&input_path) {
            let line_count = text.lines().count();
            // Create 1:1 line mappings (output line i maps to input line i)
            for i in 0..line_count {
                mappings.push((i, first_input.clone(), i));
            }
        }
    }

    mappings
}

/// Expand a `$(wildcard ...)` argument: space-separated patterns are
/// matched against the filesystem under `base` (the Makefile's
/// directory). Glob patterns (`*`, `?`, `[...]`, `**`) walk the tree
/// rooted at the pattern's literal directory prefix; literal names
/// yield themselves when they exist. Matches are returned as
/// `/`-separated paths relative to `base`, sorted and deduplicated,
/// space-joined — approximating GNU Make's directory-order output
/// with deterministic ordering. Patterns escaping `base` via `..`
/// or absolute paths are unmodeled (their matches are skipped).
fn wildcard_expand(base: &Path, arg: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for pat in arg.split_whitespace() {
        if !pat.contains(['*', '?', '[']) {
            if base.join(pat).exists() {
                out.push(pat.to_string());
            }
            continue;
        }
        // Literal directory prefix: components before the first glob.
        let comps: Vec<&str> = pat.split('/').collect();
        let glob_idx = comps
            .iter()
            .position(|c| c.contains(['*', '?', '[']))
            .unwrap_or(comps.len());
        let mut root = base.to_path_buf();
        let mut escaped = pat.starts_with('/');
        for c in &comps[..glob_idx] {
            if *c == ".." || (c.is_empty() && comps.len() > 1) {
                escaped = true;
            }
            if !c.is_empty() && *c != "." {
                root.push(c);
            }
        }
        if escaped {
            continue;
        }
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(rel) = path.strip_prefix(base) else {
                    continue;
                };
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if cargo::glob_path_match(pat, &rel_str) {
                    out.push(rel_str);
                }
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    stack.push(path);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out.join(" ")
}

fn expand_inner(
    text: &str,
    lookup: &dyn Fn(&str) -> String,
    wildcard: &dyn Fn(&str) -> String,
    depth: usize,
) -> String {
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
                    // `$(wildcard ...)` expands via the filesystem
                    // resolver; other functions (`$(shell ...)`,
                    // anything whitespace-containing) expand to empty
                    // rather than leaking garbage.
                    let value = match name.split_once(char::is_whitespace) {
                        Some(("wildcard", arg)) => wildcard(arg.trim()),
                        Some(_) => String::new(),
                        None => lookup(&name),
                    };
                    out.push_str(&expand_inner(&value, lookup, wildcard, depth + 1));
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

/// Apply a variable assignment to a target-specific variable map.
/// Like [`apply_variable`] except `+=` with no prior target
/// assignment keeps `Flavor::Append` so the effective value can append
/// to the global value at expansion time (GNU Make semantics).
fn apply_target_variable(vars: &mut BTreeMap<String, Variable>, var: Variable) {
    if var.flavor == Flavor::Append {
        if let Some(existing) = vars.get_mut(&var.name) {
            if !existing.value.is_empty() && !var.value.is_empty() {
                existing.value.push(' ');
            }
            existing.value.push_str(&var.value);
        } else {
            vars.insert(var.name.clone(), var);
        }
        return;
    }
    apply_variable(vars, var);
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

/// Substitute the matched `%` stem into a prerequisite pattern.
/// Entries without `%` are static prerequisites returned unchanged.
fn subst_stem(pattern: &str, stem: &str) -> String {
    pattern.replace('%', stem)
}

/// Parse a `target: prereqs | order-only` rule. Returns target names,
/// raw prereq strings, and raw order-only prereq strings. Returns
/// `None` for non-rule lines.
fn parse_rule(line: &str) -> Option<(Vec<String>, Vec<String>, Vec<String>)> {
    let colon = line.find(':')?;
    let targets = line[..colon].trim();
    // Other dot-targets (.DELETE_ON_ERROR, etc.) are special rules we don't
    // model; .PHONY was already handled by the caller.
    if targets.is_empty() || targets.split_whitespace().any(|t| t.starts_with('.')) {
        return None;
    }
    let mut parts = line[colon + 1..].splitn(2, '|');
    let prereqs = parts
        .next()
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let order_only = parts
        .next()
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    Some((
        targets.split_whitespace().map(str::to_string).collect(),
        prereqs,
        order_only,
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
    fn conditionals_select_arms() {
        let m = parse(
            "MODE = debug\n\
             ifdef MODE\n\
             T1 = yes\n\
             else\n\
             T1 = no\n\
             endif\n\
             ifndef MISSING\n\
             T2 = yes\n\
             endif\n\
             ifeq ($(MODE),debug)\n\
             T3 = yes\n\
             else\n\
             T3 = no\n\
             endif\n\
             ifneq (a,b)\n\
             T4 = yes\n\
             endif\n",
        );
        assert_eq!(m.variables["T1"].value, "yes");
        assert_eq!(m.variables["T2"].value, "yes");
        assert_eq!(m.variables["T3"].value, "yes");
        assert_eq!(m.variables["T4"].value, "yes");
    }

    #[test]
    fn conditional_nested_and_unclosed() {
        let m = parse(
            "A = 1\n\
             ifeq ($(A),1)\n\
             ifdef A\n\
             N = inner\n\
             endif\n\
             endif\n\
             ifeq ($(A),2)\n\
             SKIP = bad\n",
        );
        assert_eq!(m.variables["N"].value, "inner");
        assert!(!m.variables.contains_key("SKIP"));
    }

    #[test]
    fn conditional_targets_and_recipes() {
        let m = parse(
            "DEBUG = 1\n\
             ifdef DEBUG\n\
             all: dbg\n\
             \t@echo dbg\n\
             else\n\
             all: rel\n\
             endif\n",
        );
        assert_eq!(m.targets["all"].prerequisites, vec!["dbg"]);
        assert_eq!(m.targets["all"].recipe, vec!["@echo dbg"]);
    }

    #[test]
    fn order_only_prerequisites() {
        let m = parse("all: app | $(BUILD_DIR)\n\t@echo ok\n");
        let t = &m.targets["all"];
        assert_eq!(t.prerequisites, vec!["app"]);
        assert_eq!(t.order_only_prerequisites, vec!["$(BUILD_DIR)"]);
    }

    #[test]
    fn pattern_rules_match_stems() {
        let m = parse(
            "%.o: %.c | %.h\n\
             \t@cc -c $< -o $@\n\
             %.h: %.h.in\n",
        );
        assert_eq!(m.pattern_rules.len(), 2);
        let rule = &m.pattern_rules[0];
        assert_eq!(rule.target_pattern, "%.o");
        assert_eq!(rule.prerequisites, vec!["%.c"]);
        assert_eq!(rule.order_only_prerequisites, vec!["%.h"]);
        assert_eq!(rule.recipe, vec!["@cc -c $< -o $@"]);

        let no = std::collections::BTreeMap::new();
        // `foo.o` matches `%.o` with stem `foo`.
        assert_eq!(
            m.expanded_prerequisites("foo.o", &no),
            vec!["foo.c".to_string()]
        );
        // `bar.h` doesn't match `%.o` but does match `%.h` (stem `bar`).
        assert_eq!(
            m.expanded_prerequisites("bar.h", &no),
            vec!["bar.h.in".to_string()]
        );
    }

    #[test]
    fn explicit_targets_override_pattern_rules() {
        let m = parse(
            "%.o: %.c\n\
             special.o: special.asm\n",
        );
        let no = std::collections::BTreeMap::new();
        assert_eq!(
            m.expanded_prerequisites("special.o", &no),
            vec!["special.asm".to_string()]
        );
        assert_eq!(
            m.expanded_prerequisites("plain.o", &no),
            vec!["plain.c".to_string()]
        );
    }

    #[test]
    fn multi_percent_pattern_is_rejected() {
        assert!(matches!(
            parse_makefile_str(Path::new("M"), "%.o.%.x: %.c\n"),
            Err(ParseError::Unsupported(_))
        ));
    }

    #[test]
    fn wildcard_expands_against_makefile_dir() {
        let dir = std::env::temp_dir().join(format!("strata-mk-wild-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.c"), "").unwrap();
        std::fs::write(dir.join("src/b.c"), "").unwrap();
        std::fs::write(dir.join("src/c.h"), "").unwrap();
        std::fs::write(dir.join("top.c"), "").unwrap();
        let m = parse_makefile_str(
            &dir.join("Makefile"),
            "SRCS := $(wildcard src/*.c)\n\
             HDRS := $(wildcard src/*.h)\n\
             all: $(SRCS) $(HDRS)\n",
        )
        .unwrap();
        let no = std::collections::BTreeMap::new();
        // Wildcard expands against the Makefile's directory, sorted.
        assert_eq!(m.effective_value("SRCS", &no), "src/a.c src/b.c");
        assert_eq!(m.effective_value("HDRS", &no), "src/c.h");
        // `*.c` inside a wildcard only matches top-level entries.
        assert_eq!(m.expand("$(wildcard *.c)"), "top.c".to_string());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_specific_variables() {
        let m = parse(
            "CFLAGS = -O2\n\
             foo.o: CFLAGS = -O0 -g\n\
             foo.o: foo.c\n\
             bar.o: foo.c\n",
        );
        let no = std::collections::BTreeMap::new();
        // Target-specific var overrides the global for that target's
        // prerequisite expansion; other targets see the global value.
        assert_eq!(m.expand_for_target("foo.o", "$(CFLAGS)", &no), "-O0 -g");
        assert_eq!(m.expand("$(CFLAGS)"), "-O2");
        // `+=` accumulates onto the global value for that target.
        let m2 = parse("X = a\nt: X += b\nu: x\n");
        assert_eq!(m2.expand_for_target("t", "$(X)", &no), "a b");
        assert_eq!(m2.expand_for_target("u", "$(X)", &no), "a");
    }

    #[test]
    fn rejects_unsupported_constructs() {
        // `include` of a missing file is an I/O error (GNU Make
        // semantics); conditionals remain unsupported.
        assert!(matches!(
            parse_makefile_str(Path::new("M"), "include other.mk\n"),
            Err(ParseError::Io(_))
        ));
        // Conditionals are supported; stray `else`/`endif` are malformed.
        assert!(matches!(
            parse_makefile_str(Path::new("M"), "else\n"),
            Err(ParseError::Malformed { .. })
        ));
    }

    #[test]
    fn include_merges_targets_and_variables() {
        let dir = std::env::temp_dir().join(format!("strata-mk-inc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("vars.mk"), "NAME = included\nFLAGS := -O2\n").unwrap();
        std::fs::write(
            dir.join("rules.mk"),
            ".PHONY: build\nbuild: $(NAME).o\n\tcc $(FLAGS) -o $@ $<\n",
        )
        .unwrap();
        let m = parse_makefile_str(
            &dir.join("Makefile"),
            "include vars.mk rules.mk\nall: build\n",
        )
        .unwrap();
        assert_eq!(m.variables["NAME"].value, "included");
        assert!(m.targets["build"].phony);
        // Prerequisites stay raw; expansion happens at query time.
        assert_eq!(m.targets["build"].prerequisites, vec!["$(NAME).o"]);
        assert_eq!(
            m.expanded_prerequisites("build", &BTreeMap::new()),
            vec!["included.o".to_string()]
        );
        assert_eq!(m.targets["all"].prerequisites, vec!["build"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dash_include_missing_is_skipped() {
        let dir = std::env::temp_dir().join(format!("strata-mk-dinc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let m = parse_makefile_str(
            &dir.join("Makefile"),
            "-include missing.mk\nsinclude also-missing.mk\nall:\n",
        )
        .unwrap();
        assert!(m.targets.contains_key("all"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn include_recursion_is_guarded() {
        let dir = std::env::temp_dir().join(format!("strata-mk-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mk"), "include b.mk\nA = 1\n").unwrap();
        std::fs::write(dir.join("b.mk"), "include a.mk\nB = 2\n").unwrap();
        let m = parse_makefile_str(&dir.join("Makefile"), "include a.mk\n").unwrap();
        assert_eq!(m.variables["A"].value, "1");
        assert_eq!(m.variables["B"].value, "2");
        let _ = std::fs::remove_dir_all(&dir);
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

        // Generated artifact detection: app/src/gen.rs is generated by sed.
        assert!(!m.generated_artifacts.is_empty());
        let gen_artifact = m
            .generated_artifacts
            .iter()
            .find(|a| a.output_path.as_path() == Path::new("app/src/gen.rs"))
            .expect("should detect app/src/gen.rs as generated");
        assert_eq!(gen_artifact.generator, "sed");
        assert!(gen_artifact
            .inputs
            .iter()
            .any(|i| i.to_str().unwrap().contains("greeting.rs.in")));
        assert!(gen_artifact
            .inputs
            .iter()
            .any(|i| i.to_str().unwrap().contains("config.txt")));
        // Should have line-based range mappings (4 lines in the input template).
        assert_eq!(gen_artifact.range_mappings.len(), 4);
        // Check that mappings are 1:1 (output line i maps to input line i).
        for (i, (out_line, _input_file, in_line)) in gen_artifact.range_mappings.iter().enumerate()
        {
            assert_eq!(*out_line, i);
            assert_eq!(*in_line, i);
        }

        // Dependency graph extraction.
        let dep_graph = m.dependency_graph(&BTreeMap::new());
        assert!(dep_graph.contains_node("all"));
        assert!(dep_graph.contains_node("build"));
        assert!(dep_graph.contains_node("codegen"));
        assert!(dep_graph.has_edge("all", "report"));
        assert!(dep_graph.has_edge("report", "transform"));
        assert!(dep_graph.has_edge("transform", "build"));
        assert!(dep_graph.has_edge("build", "codegen"));
        assert!(dep_graph.has_edge("codegen", "app/src/gen.rs"));
    }

    #[test]
    fn include_chain_depth_is_bounded() {
        // A chain of distinct includes deeper than MAX_INCLUDE_DEPTH
        // must error rather than recurse until the stack overflows
        // (roadmap 4.4 input hardening).
        let dir =
            std::env::temp_dir().join(format!("strata-make-include-depth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = MAX_INCLUDE_DEPTH + 5;
        for i in 0..n {
            let text = if i + 1 < n {
                format!("include inc{}.mk\n", i + 1)
            } else {
                String::new()
            };
            std::fs::write(dir.join(format!("inc{i}.mk")), text).unwrap();
        }
        let err = parse_makefile(&dir.join("inc0.mk")).unwrap_err();
        assert!(matches!(err, ParseError::Unsupported(_)), "{err:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
