//! CMakeLists.txt build-model parsing (roadmap item 2.4).
//!
//! Parses the documented subset of a CMake project into a
//! [`CMakeModel`]: minimum version, project name, `set()` variables
//! with `${VAR}` expansion, targets (`add_executable`,
//! `add_library`, `add_custom_target`), per-target properties
//! (`target_link_libraries`, `target_include_directories`,
//! `target_compile_definitions`, `target_sources`), generated
//! artifacts (`add_custom_command` OUTPUT/COMMAND/DEPENDS), and
//! project-structure references (`include()`, `add_subdirectory()`).
//!
//! # Documented subset and approximations
//!
//! - Commands are `name(arg arg ...)` with nested parentheses,
//!   double-quoted strings, and `#` comments handled.
//! - `if`/`elseif`/`else`/`endif` conditions are evaluated at parse
//!   time over a documented subset (see [`eval_condition`]): constants,
//!   variable truthiness, `NOT`, parenthesized sub-expressions,
//!   `DEFINED`/`EXISTS`/`IS_*` unary tests, and `STREQUAL`/`STRLESS`/
//!   `STRGREATER`/numeric/`IN_LIST`/`IS_NEWER_THAN` binary tests, with
//!   CMake's precedence (parens > unary > binary > `NOT` > `AND`/`OR`
//!   left-to-right). `AND`/`OR` do not short-circuit. Conditions that
//!   cannot be decided (unknown commands like `MATCHES`, `COMMAND`,
//!   `POLICY`, `TARGET`, `VERSION_*` comparisons, toolchain/generator
//!   variables such as `MSVC`/`CMAKE_GENERATOR`) are treated as
//!   unknown and every branch's commands are collected — the same
//!   over-approximation as before. Platform-identity variables
//!   (`WIN32`/`UNIX`/`APPLE`/`CMAKE_SYSTEM_NAME`, ...) stay unknown
//!   by default but become decided when a platform preset is applied
//!   via [`CMakeModel::set_platform`] / `parse_cmake_with_platform`
//!   (`windows`, `linux`, `macos`, `unix`); unset identity vars are
//!   then false while toolchain vars remain unknown.
//! - `foreach`, `while`, `function`/`macro` blocks are processed
//!   transparently: every iteration's commands are collected once
//!   (an over-approximation — loop and function semantics are not
//!   modeled). `return()` stops processing of the current file,
//!   including when nested inside a taken `if` branch.
//! - Generator expressions (`$<...>`) are evaluated where decidable:
//!   `expand` resolves the statically-decidable subset — `BOOL`,
//!   `IF`, `AND`/`OR`/`NOT`, the `STREQUAL`/`STRLESS`/`STRGREATER`/
//!   `EQUAL`/`LESS`/`LESS_EQUAL`/`GREATER`/`GREATER_EQUAL` comparisons,
//!   `JOIN`, `LOWER_CASE`/`UPPER_CASE`, and `REMOVE_DUPLICATES`.
//!   Config-, target-, and platform-dependent expressions
//!   (`$<CONFIG>`, `$<TARGET_FILE:t>`, `$<PLATFORM_ID>`, ...) are
//!   left verbatim. Lists with `;` separators are preserved as
//!   single strings; `ENV{...}` references are expanded from the
//!   process environment where the evaluation context requires a
//!   value.
//! - `include()` files that exist on disk are processed recursively,
//!   resolved relative to the including file's directory first and then
//!   each entry of `CMAKE_MODULE_PATH` (semicolon-separated; relative
//!   entries resolve against the including file's directory, matching
//!   CMake's search order); `add_subdirectory()` directories
//!   containing a `CMakeLists.txt` are processed the same way. Each
//!   file is processed at most once (cycle guard via canonical paths).
//!   Includes that don't resolve to a file (e.g. `find_package`
//!   modules) are recorded but not followed. `module()` files are
//!   ignored. `list(APPEND var ...)` updates variables
//!   (semicolon-separated); other `list` subcommands are ignored.
//! - Directory scopes are modeled for `add_subdirectory()`: the child
//!   inherits a copy of the parent's variables, `set()` inside the
//!   child does not leak back, and `set(... PARENT_SCOPE ...)` writes
//!   are applied to the enclosing scope when the child finishes.
//!   `include()` shares the includer's scope. Cache variables are
//!   modeled as a single global map shared by all directory scopes:
//!   `set(VAR v... CACHE|INTERNAL ...)` writes the cache entry
//!   (without `FORCE` an existing entry is kept), `option()` creates
//!   a cache entry when the name is undefined, and `unset(VAR CACHE)`
//!   removes it. Normal variables shadow cache entries; `unset(VAR)`
//!   removes only the normal variable, revealing the cache entry.
//!   `DEFINED VAR` is true when either scope defines the name and
//!   `DEFINED CACHE{VAR}` checks the cache only. `unset(VAR
//!   PARENT_SCOPE)` and cache types other than `CACHE`/`INTERNAL`
//!   are approximated.
//! - Unknown commands are ignored.

use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::MAX_INCLUDE_DEPTH;

/// A CMake build target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CMakeTarget {
    pub name: String,
    pub kind: TargetKind,
    /// Source files and other arguments as written (relative to
    /// [`CMakeTarget::dir`]).
    pub sources: Vec<String>,
    pub link_libraries: Vec<String>,
    pub include_directories: Vec<String>,
    pub compile_definitions: Vec<String>,
    /// Directory scope the target was declared in, relative to the
    /// manifest's directory (empty = the manifest directory itself;
    /// absolute when the declaring file sits outside the manifest
    /// tree). `include()`d files record the *includer's* scope —
    /// CMake executes included commands in the includer's directory
    /// scope.
    pub dir: PathBuf,
}

/// Kind of CMake target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum TargetKind {
    Executable,
    Library,
    Custom,
}

impl TargetKind {
    pub fn name(self) -> &'static str {
        match self {
            TargetKind::Executable => "executable",
            TargetKind::Library => "library",
            TargetKind::Custom => "custom",
        }
    }
}

/// A file produced by `add_custom_command`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CMakeGenerated {
    /// Declared OUTPUT path(s), first entry is the primary output
    /// (relative to [`CMakeGenerated::dir`]).
    pub outputs: Vec<String>,
    /// COMMAND arguments as written (unexpanded `${VAR}` resolved).
    pub command: Vec<String>,
    /// DEPENDS paths (relative to [`CMakeGenerated::dir`]).
    pub depends_on: Vec<String>,
    /// Directory scope the command was declared in — same semantics
    /// as [`CMakeTarget::dir`].
    pub dir: PathBuf,
}

/// A parsed CMake project model.
#[derive(Debug, Clone, Serialize)]
pub struct CMakeModel {
    pub manifest: PathBuf,
    pub min_version: Option<String>,
    pub project_name: Option<String>,
    /// `set()` variables (last write wins), `${VAR}`-expanded values.
    pub variables: BTreeMap<String, String>,
    /// Cache variables (`set(... CACHE|INTERNAL ...)`, `option()`),
    /// shared by all directory scopes. Normal `variables` shadow
    /// cache entries of the same name.
    pub cache_variables: BTreeMap<String, String>,
    /// Targets in declaration order.
    pub targets: Vec<CMakeTarget>,
    pub generated: Vec<CMakeGenerated>,
    /// `include()` file arguments, `${VAR}`-expanded, in order.
    pub includes: Vec<String>,
    /// `add_subdirectory()` directory arguments, `${VAR}`-expanded,
    /// in order.
    pub subdirectories: Vec<String>,
    /// Platform/toolchain built-in variables (`WIN32`, `UNIX`,
    /// `APPLE`, `CMAKE_SYSTEM_NAME`, ...) populated by
    /// [`CMakeModel::set_platform`]. Empty means platform-dependent
    /// conditions stay unknown (both `if` arms kept) — the sound
    /// default. When populated, `if(WIN32)`-style conditions and
    /// `${WIN32}` references resolve to decided values.
    #[serde(default)]
    pub platform_vars: BTreeMap<String, String>,
}

impl CMakeModel {
    fn empty(manifest: PathBuf) -> Self {
        CMakeModel {
            manifest,
            min_version: None,
            project_name: None,
            variables: BTreeMap::new(),
            cache_variables: BTreeMap::new(),
            targets: Vec::new(),
            generated: Vec::new(),
            includes: Vec::new(),
            subdirectories: Vec::new(),
            platform_vars: BTreeMap::new(),
        }
    }

    /// Populate platform built-in variables for a named target
    /// platform, replacing any previous platform selection. Supported
    /// names: `windows`, `linux`, `macos` (alias `darwin`), and `unix`
    /// (generic UNIX without OS specifics). Unknown names leave the
    /// map unchanged.
    ///
    /// Only variables certain for the platform are set; compiler- and
    /// generator-specific built-ins (`MSVC`, `CMAKE_GENERATOR`, ...)
    /// remain unknown so their conditions keep both arms.
    pub fn set_platform(&mut self, platform: &str) {
        let (system, mut vars) = match platform.to_ascii_lowercase().as_str() {
            "windows" => (
                "Windows",
                vec![("WIN32", "TRUE"), ("CMAKE_HOST_WIN32", "TRUE")],
            ),
            "linux" => ("Linux", vec![("UNIX", "TRUE"), ("LINUX", "TRUE")]),
            "macos" | "darwin" => ("Darwin", vec![("UNIX", "TRUE"), ("APPLE", "TRUE")]),
            "unix" => ("Linux", vec![("UNIX", "TRUE")]),
            _ => return,
        };
        vars.push(("CMAKE_SYSTEM_NAME", system));
        self.platform_vars = vars
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    }

    /// Expand `${VAR}` references in `text` using model variables,
    /// then evaluate decidable generator expressions (`$<...>`).
    /// Unknown variables expand to empty. `$ENV{...}` is left as-is.
    pub fn expand(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("${") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            if let Some(end) = after.find('}') {
                let name = &after[..end];
                if name.starts_with("ENV{") {
                    out.push_str(&rest[..start + end + 3]);
                } else {
                    out.push_str(&self.var_value(name).cloned().unwrap_or_default());
                }
                rest = &after[end + 1..];
            } else {
                out.push_str(&rest[start..]);
                return out;
            }
        }
        out.push_str(rest);
        self.expand_genex(&out)
    }

    /// Evaluate generator expressions (`$<OP:args>`) that are
    /// decidable without configure/generate-time knowledge. See the
    /// module docs for the supported subset; everything else is left
    /// verbatim.
    fn expand_genex(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("$<") {
            out.push_str(&rest[..start]);
            let inner_start = start + 2;
            match genex_end(&rest[inner_start..]) {
                Some(end) => {
                    let body = &rest[inner_start..inner_start + end];
                    match eval_genex(self, body) {
                        Some(v) => out.push_str(&v),
                        None => out.push_str(&rest[start..inner_start + end + 1]),
                    }
                    rest = &rest[inner_start + end + 1..];
                }
                None => {
                    out.push_str(&rest[start..]);
                    return out;
                }
            }
        }
        out.push_str(rest);
        out
    }

    /// Value visible to `${VAR}` expansion: the normal variable when
    /// set, otherwise the cache entry.
    fn var_value(&self, name: &str) -> Option<&String> {
        self.variables
            .get(name)
            .or_else(|| self.cache_variables.get(name))
            .or_else(|| self.platform_vars.get(name))
    }

    /// Whether `name` is defined in either the normal or cache scope.
    fn var_defined(&self, name: &str) -> bool {
        self.variables.contains_key(name) || self.cache_variables.contains_key(name)
    }

    /// Target by name.
    pub fn target(&self, name: &str) -> Option<&CMakeTarget> {
        self.targets.iter().find(|t| t.name == name)
    }
}

/// Parse errors for malformed command syntax.
#[derive(Debug)]
pub enum CMakeError {
    Io(io::Error),
    UnbalancedParens { line: usize },
}

impl std::fmt::Display for CMakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CMakeError::Io(e) => write!(f, "{e}"),
            CMakeError::UnbalancedParens { line } => {
                write!(f, "unbalanced parentheses at line {line}")
            }
        }
    }
}

impl std::error::Error for CMakeError {}

impl From<io::Error> for CMakeError {
    fn from(e: io::Error) -> Self {
        CMakeError::Io(e)
    }
}

/// Parse a CMakeLists.txt file, following `include()` and
/// `add_subdirectory()` references that resolve on disk.
pub fn parse_cmake(path: &Path) -> Result<CMakeModel, CMakeError> {
    parse_cmake_with_platform(path, None)
}

/// [`parse_cmake`] with a target platform preset applied before
/// processing: `platform` names a preset for
/// [`CMakeModel::set_platform`] (`windows`, `linux`, `macos`, `unix`).
/// Platform-dependent `if()` conditions then resolve to decided
/// values instead of keeping both arms.
pub fn parse_cmake_with_platform(
    path: &Path,
    platform: Option<&str>,
) -> Result<CMakeModel, CMakeError> {
    let mut model = CMakeModel::empty(path.to_path_buf());
    if let Some(p) = platform {
        model.set_platform(p);
    }
    let mut visited = HashSet::new();
    process_file(path, &mut model, &mut visited)?;
    Ok(model)
}

/// Processing context for one CMake file (or included file). `dir`
/// is the directory used to resolve relative paths in `EXISTS` and
/// friends. `parent_writes` collects `set(... PARENT_SCOPE ...)`
/// writes while a subdirectory file is being processed; it is `None`
/// at directory top level and inside `include()`d files that are not
/// themselves inside a subdirectory (where `PARENT_SCOPE` degrades to
/// a normal `set` — a documented approximation).
struct Processor<'a> {
    model: &'a mut CMakeModel,
    dir: PathBuf,
    /// Directory scope for recorded path fields, relative to the
    /// manifest's directory (see [`CMakeTarget::dir`]). `dir` resolves
    /// `EXISTS`-style tests; `scope_dir` is the CMake directory scope
    /// — `include()`d files inherit the includer's scope while
    /// `add_subdirectory()` files get their own.
    scope_dir: PathBuf,
    visited: &'a mut HashSet<PathBuf>,
    parent_writes: Option<&'a mut Vec<(String, String)>>,
    /// Whether `include()`/`add_subdirectory()` references are
    /// followed on disk (`parse_cmake_str` sets this false — there is
    /// no meaningful filesystem context for in-memory source).
    follow_files: bool,
    /// Current include/subdirectory recursion depth — bounded by
    /// [`MAX_INCLUDE_DEPTH`] so hostile include chains cannot
    /// overflow the stack (roadmap 4.4 input hardening).
    depth: usize,
}

/// Process one CMake file's commands into `model`, recursing into
/// resolvable `include()`/`add_subdirectory()` targets. `visited`
/// holds canonical paths already processed (each file runs at most
/// once).
fn process_file(
    path: &Path,
    model: &mut CMakeModel,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), CMakeError> {
    process_file_scoped(path, model, visited, None, 0)
}

/// `process_file` with an optional `PARENT_SCOPE` write sink used
/// when the file is a subdirectory's CMakeLists.txt. `depth` is the
/// include/subdirectory recursion level.
fn process_file_scoped(
    path: &Path,
    model: &mut CMakeModel,
    visited: &mut HashSet<PathBuf>,
    parent_writes: Option<&mut Vec<(String, String)>>,
    depth: usize,
) -> Result<(), CMakeError> {
    if depth > MAX_INCLUDE_DEPTH {
        return Err(CMakeError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            "include depth limit exceeded",
        )));
    }
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let text = fs::read_to_string(path)?;
    let dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    // Directory scope for recorded paths: this file's directory
    // relative to the manifest's directory when expressible
    // (absolute fallback for files outside the manifest tree).
    let manifest_dir = model
        .manifest
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let scope_dir = dir
        .strip_prefix(&manifest_dir)
        .map(|r| r.to_path_buf())
        .unwrap_or_else(|_| dir.clone());
    let cmds = commands(&text)?;
    let mut proc = Processor {
        model,
        dir,
        scope_dir,
        visited,
        parent_writes,
        follow_files: true,
        depth,
    };
    proc.process_commands(&cmds)?;
    Ok(())
}

impl Processor<'_> {
    /// Process a command list, handling `if`/`elseif`/`else`/`endif`
    /// branches and `return()`. Returns `Ok(true)` when a `return()`
    /// command was hit, so callers can propagate it to the enclosing
    /// file scope.
    fn process_commands(&mut self, cmds: &[Command]) -> Result<bool, CMakeError> {
        let mut i = 0usize;
        while i < cmds.len() {
            let cmd = &cmds[i];
            i += 1;
            if cmd.name == "if" {
                let (branches, next) = collect_if_branches(cmds, i, cmd.args.clone());
                i = next;
                // `taken` records a definitely-true branch; unknown
                // conditions still have their bodies processed
                // (over-approximation).
                let mut taken = false;
                for branch in &branches {
                    if taken {
                        break;
                    }
                    // Evaluate the condition once: `Some(true)` takes the
                    // branch, `Some(false)` skips it, `None` (unknown)
                    // processes it without marking the chain decided.
                    let mut cond_true = false;
                    match &branch.cond {
                        None => {}
                        Some(cond) => match self.eval_condition(cond) {
                            Some(true) => cond_true = true,
                            Some(false) => continue,
                            None => {}
                        },
                    }
                    if self.process_commands(&cmds[branch.start..branch.end])? {
                        return Ok(true);
                    }
                    if branch.cond.is_none() || cond_true {
                        taken = true;
                    }
                }
                continue;
            }
            self.apply_command(&cmd.name, &cmd.args);
            match cmd.name.as_str() {
                "return" => return Ok(true),
                "include" if self.follow_files => {
                    if let Some(f) = cmd.args.first() {
                        self.follow_include(f)?;
                    }
                }
                "add_subdirectory" if self.follow_files => {
                    if let Some(d) = cmd.args.first() {
                        self.follow_subdirectory(d)?;
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

/// One arm of an `if`/`elseif`/`else` chain. `cond` is `None` for
/// the `else` arm.
struct IfBranch {
    cond: Option<Vec<String>>,
    start: usize,
    end: usize,
}

/// Collect the arms of an `if` command whose condition args are
/// `if_args`, scanning `cmds` from index `start` (just past the `if`)
/// to the matching `endif`. Returns the arms and the index just past
/// `endif` (or `cmds.len()` when unclosed — the remainder is treated
/// as the final arm's body).
fn collect_if_branches(
    cmds: &[Command],
    start: usize,
    if_args: Vec<String>,
) -> (Vec<IfBranch>, usize) {
    let mut branches = Vec::new();
    let mut depth = 1i32;
    let mut cond = Some(if_args);
    let mut body_start = start;
    let mut j = start;
    while j < cmds.len() {
        match cmds[j].name.as_str() {
            "if" => depth += 1,
            "endif" => {
                depth -= 1;
                if depth == 0 {
                    branches.push(IfBranch {
                        cond,
                        start: body_start,
                        end: j,
                    });
                    return (branches, j + 1);
                }
            }
            "elseif" if depth == 1 => {
                branches.push(IfBranch {
                    cond,
                    start: body_start,
                    end: j,
                });
                cond = Some(cmds[j].args.clone());
                body_start = j + 1;
            }
            "else" if depth == 1 => {
                branches.push(IfBranch {
                    cond,
                    start: body_start,
                    end: j,
                });
                cond = None;
                body_start = j + 1;
            }
            _ => {}
        }
        j += 1;
    }
    branches.push(IfBranch {
        cond,
        start: body_start,
        end: cmds.len(),
    });
    (branches, cmds.len())
}

impl Processor<'_> {
    /// Follow an `include(file)` reference. Resolution order matches
    /// CMake: the including file's directory first, then each entry of
    /// `CMAKE_MODULE_PATH` (semicolon-separated; relative entries
    /// resolve against the including file's directory). The first
    /// match wins. Included files share the current variable scope.
    fn follow_include(&mut self, arg: &str) -> Result<(), CMakeError> {
        if self.depth >= MAX_INCLUDE_DEPTH {
            return Err(CMakeError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "include depth limit exceeded",
            )));
        }
        let expanded = self.model.expand(arg);
        let candidate = self.dir.join(&expanded);
        if candidate.is_file() {
            let canon = candidate
                .canonicalize()
                .unwrap_or_else(|_| candidate.clone());
            if self.visited.insert(canon) {
                let text = fs::read_to_string(&candidate)?;
                let dir = candidate
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                let cmds = commands(&text)?;
                let mut sub = Processor {
                    model: &mut *self.model,
                    dir,
                    // `include()` does not create a directory scope —
                    // recorded paths stay relative to the includer.
                    scope_dir: self.scope_dir.clone(),
                    visited: &mut *self.visited,
                    parent_writes: self.parent_writes.as_deref_mut(),
                    follow_files: self.follow_files,
                    depth: self.depth + 1,
                };
                sub.process_commands(&cmds)?;
            }
            return Ok(());
        }
        let module_path = self.model.var_value("CMAKE_MODULE_PATH").cloned();
        if let Some(module_path) = module_path {
            for entry in module_path.split(';').filter(|e| !e.is_empty()) {
                let candidate = self.dir.join(entry).join(&expanded);
                if candidate.is_file() {
                    let canon = candidate
                        .canonicalize()
                        .unwrap_or_else(|_| candidate.clone());
                    if self.visited.insert(canon) {
                        let text = fs::read_to_string(&candidate)?;
                        let dir = candidate
                            .parent()
                            .map(|p| p.to_path_buf())
                            .unwrap_or_else(|| PathBuf::from("."));
                        let cmds = commands(&text)?;
                        let mut sub = Processor {
                            model: &mut *self.model,
                            dir,
                            scope_dir: self.scope_dir.clone(),
                            visited: &mut *self.visited,
                            parent_writes: self.parent_writes.as_deref_mut(),
                            follow_files: self.follow_files,
                            depth: self.depth + 1,
                        };
                        sub.process_commands(&cmds)?;
                    }
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Follow an `add_subdirectory(dir)` reference when
    /// `<dir>/CMakeLists.txt` exists. The child runs in a directory
    /// scope: it inherits a copy of the current variables, its `set()`
    /// writes do not leak back, and `set(... PARENT_SCOPE ...)`
    /// writes are applied to this scope afterwards.
    fn follow_subdirectory(&mut self, arg: &str) -> Result<(), CMakeError> {
        let expanded = self.model.expand(arg);
        let candidate = self.dir.join(&expanded).join("CMakeLists.txt");
        if !candidate.is_file() {
            return Ok(());
        }
        let saved_vars = self.model.variables.clone();
        let mut pw: Vec<(String, String)> = Vec::new();
        let result = process_file_scoped(
            &candidate,
            self.model,
            self.visited,
            Some(&mut pw),
            self.depth + 1,
        );
        // Restore the parent scope, then apply PARENT_SCOPE writes
        // collected inside the child (and its own subdirectories).
        let _child_vars = std::mem::replace(&mut self.model.variables, saved_vars);
        for (k, v) in pw {
            self.model.variables.insert(k, v);
        }
        result
    }
}

/// Parse in-memory CMake source without following file references
/// (no filesystem context for resolution; `EXISTS`-style tests in
/// `if` conditions resolve relative to the manifest's directory).
pub fn parse_cmake_str(path: PathBuf, text: &str) -> Result<CMakeModel, CMakeError> {
    let mut model = CMakeModel::empty(path.clone());
    let dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let cmds = commands(text)?;
    let mut visited = HashSet::new();
    let mut proc = Processor {
        model: &mut model,
        dir,
        scope_dir: PathBuf::new(),
        visited: &mut visited,
        parent_writes: None,
        follow_files: false,
        depth: 0,
    };
    proc.process_commands(&cmds)?;
    Ok(model)
}

/// One parsed `name(args)` command.
struct Command {
    name: String,
    args: Vec<String>,
}

/// Extract all commands from CMake source. Handles nested parentheses,
/// double quotes, and `#` comments.
fn commands(text: &str) -> Result<Vec<Command>, CMakeError> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let line_of = |pos: usize| text[..pos.min(text.len())].matches('\n').count() + 1;

    while i < chars.len() {
        let c = chars[i];
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // Command name: [A-Za-z_][A-Za-z0-9_]*
        if !(c.is_ascii_alphabetic() || c == '_') {
            i += 1;
            continue;
        }
        let name_start = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        // Skip whitespace to '('
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '(' {
            continue; // not a command invocation (e.g. inside args)
        }
        i += 1; // consume '('
                // Collect args until matching ')'.
        let mut depth = 1i32;
        let mut arg = String::new();
        let mut args = Vec::new();
        let mut in_quote = false;
        while i < chars.len() && depth > 0 {
            let ch = chars[i];
            if in_quote {
                if ch == '"' {
                    in_quote = false;
                } else if ch == '\\' && i + 1 < chars.len() {
                    arg.push(ch);
                    i += 1;
                    arg.push(chars[i]);
                } else {
                    arg.push(ch);
                }
                i += 1;
                continue;
            }
            match ch {
                '"' => {
                    in_quote = true;
                    i += 1;
                }
                '#' => {
                    while i < chars.len() && chars[i] != '\n' {
                        i += 1;
                    }
                }
                '(' => {
                    depth += 1;
                    arg.push(ch);
                    i += 1;
                }
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        push_arg(&mut args, &mut arg);
                        i += 1;
                    } else {
                        arg.push(ch);
                        i += 1;
                    }
                }
                c if c.is_whitespace() => {
                    push_arg(&mut args, &mut arg);
                    i += 1;
                }
                _ => {
                    arg.push(ch);
                    i += 1;
                }
            }
        }
        if depth > 0 {
            return Err(CMakeError::UnbalancedParens {
                line: line_of(name_start * 4), // approximate; char->byte drift ok for diagnostics
            });
        }
        out.push(Command { name, args });
    }
    Ok(out)
}

fn push_arg(args: &mut Vec<String>, arg: &mut String) {
    let trimmed = arg.trim();
    if !trimmed.is_empty() {
        args.push(trimmed.to_string());
    }
    arg.clear();
}

impl Processor<'_> {
    /// Apply one command to the model. Unknown commands are ignored.
    fn apply_command(&mut self, name: &str, args: &[String]) {
        match name {
            "cmake_minimum_required" => {
                if let Some(i) = args.iter().position(|a| a == "VERSION") {
                    self.model.min_version = args.get(i + 1).cloned();
                }
            }
            "project" => {
                if self.model.project_name.is_none() {
                    if let Some(n) = args.first() {
                        self.model.project_name = Some(n.clone());
                    }
                }
            }
            "set" => {
                if args.len() >= 2 {
                    // Scope keywords terminate the value list:
                    // `set(VAR v... CACHE|PARENT_SCOPE|INTERNAL ...)`.
                    let kw = args[1..]
                        .iter()
                        .position(|a| matches!(a.as_str(), "CACHE" | "PARENT_SCOPE" | "INTERNAL"));
                    let (value_args, scope) = match kw {
                        Some(p) => (&args[1..1 + p], Some(args[1 + p].as_str())),
                        None => (&args[1..], None),
                    };
                    let value = value_args.join(" ");
                    let expanded = self.model.expand(&value);
                    match scope {
                        Some("PARENT_SCOPE") => {
                            if let Some(pw) = self.parent_writes.as_mut() {
                                pw.push((args[0].clone(), expanded));
                                return;
                            }
                            // No enclosing directory scope: degrade to a
                            // normal set (documented approximation).
                            self.model.variables.insert(args[0].clone(), expanded);
                        }
                        Some("CACHE") | Some("INTERNAL") => {
                            // Cache entries are global. Without FORCE an
                            // existing entry keeps its value.
                            let force = args[1..].iter().any(|a| a.eq_ignore_ascii_case("FORCE"));
                            if force || !self.model.cache_variables.contains_key(&args[0]) {
                                self.model.cache_variables.insert(args[0].clone(), expanded);
                            }
                        }
                        _ => {
                            self.model.variables.insert(args[0].clone(), expanded);
                        }
                    }
                }
            }
            "unset" => {
                // unset(var... [CACHE|PARENT_SCOPE]) — removes the named
                // variables from the given scope (normal scope by
                // default). PARENT_SCOPE unsets degrade to a normal-scope
                // unset (documented approximation).
                let scope_pos = args
                    .iter()
                    .position(|a| matches!(a.as_str(), "CACHE" | "PARENT_SCOPE"));
                let (names, scope) = match scope_pos {
                    Some(p) => (&args[..p], Some(args[p].as_str())),
                    None => (args, None),
                };
                for name in names {
                    match scope {
                        Some("CACHE") => {
                            self.model.cache_variables.remove(name);
                        }
                        _ => {
                            self.model.variables.remove(name);
                        }
                    }
                }
            }
            "option" => {
                // option(VAR "help" [value]) — creates a cache entry when
                // the name is undefined in either scope.
                if args.len() >= 2 && !self.model.var_defined(&args[0]) {
                    let raw = args.get(2).cloned().unwrap_or_else(|| "OFF".to_string());
                    let expanded = self.model.expand(&raw);
                    self.model.cache_variables.insert(args[0].clone(), expanded);
                }
            }
            "add_executable" | "add_library" | "add_custom_target" => {
                if let Some(t) = make_target(name, args, &self.scope_dir) {
                    self.model.targets.push(t);
                }
            }
            "target_link_libraries"
            | "target_include_directories"
            | "target_compile_definitions"
            | "target_sources" => {
                if let Some(tname) = args.first() {
                    if let Some(target) = self.model.targets.iter_mut().find(|t| &t.name == tname) {
                        let rest: Vec<String> = args[1..].to_vec();
                        match name {
                            "target_link_libraries" => target.link_libraries.extend(rest),
                            "target_include_directories" => target.include_directories.extend(rest),
                            "target_compile_definitions" => target.compile_definitions.extend(rest),
                            _ => target.sources.extend(rest),
                        }
                    }
                }
            }
            "add_custom_command" => {
                if let Some(g) = parse_custom_command(self.model, args, &self.scope_dir) {
                    self.model.generated.push(g);
                }
            }
            "include" => {
                if let Some(f) = args.first() {
                    let expanded = self.model.expand(f);
                    self.model.includes.push(expanded);
                }
            }
            "list" => {
                // `list(APPEND var items...)` is the common way to build
                // semicolon-separated variables such as CMAKE_MODULE_PATH.
                if args.len() >= 3 && args[0].eq_ignore_ascii_case("APPEND") {
                    let items = args[2..]
                        .iter()
                        .map(|a| self.model.expand(a))
                        .collect::<Vec<_>>()
                        .join(";");
                    // Seed from the effective value so appending to a
                    // cache-only variable keeps its contents (the result
                    // lands in the normal scope, shadowing the cache).
                    let mut entry = self.model.var_value(&args[1]).cloned().unwrap_or_default();
                    if !entry.is_empty() && !items.is_empty() {
                        entry.push(';');
                    }
                    entry.push_str(&items);
                    self.model.variables.insert(args[1].clone(), entry);
                }
            }
            "add_subdirectory" => {
                if let Some(d) = args.first() {
                    let expanded = self.model.expand(d);
                    self.model.subdirectories.push(expanded);
                }
            }
            _ => {}
        }
    }
}

fn make_target(cmd: &str, args: &[String], dir: &Path) -> Option<CMakeTarget> {
    let name = args.first()?.clone();
    let (kind, rest_start) = match cmd {
        "add_executable" => (TargetKind::Executable, 1),
        "add_library" => {
            // Optional type keyword: STATIC/SHARED/MODULE/OBJECT/INTERFACE/ALIAS/IMPORTED.
            let skip = if args.get(1).is_some_and(|a| {
                matches!(
                    a.to_ascii_uppercase().as_str(),
                    "STATIC" | "SHARED" | "MODULE" | "OBJECT" | "INTERFACE" | "ALIAS" | "IMPORTED"
                )
            }) {
                2
            } else {
                1
            };
            (TargetKind::Library, skip)
        }
        _ => (TargetKind::Custom, 1),
    };
    Some(CMakeTarget {
        name,
        kind,
        sources: args.get(rest_start..).unwrap_or(&[]).to_vec(),
        link_libraries: Vec::new(),
        include_directories: Vec::new(),
        compile_definitions: Vec::new(),
        dir: dir.to_path_buf(),
    })
}

/// Parse `add_custom_command(OUTPUT ... COMMAND ... DEPENDS ...)`.
/// Keyword sections split the argument list.
fn parse_custom_command(model: &CMakeModel, args: &[String], dir: &Path) -> Option<CMakeGenerated> {
    let mut outputs = Vec::new();
    let mut command = Vec::new();
    let mut depends = Vec::new();
    let mut section = "";
    for arg in args {
        match arg.as_str() {
            "OUTPUT" => section = "output",
            "COMMAND" => section = "command",
            "DEPENDS" => section = "depends",
            "BYPRODUCTS" | "IMPLICIT_OUTPUTS" | "IMPLICIT_DEPENDS" | "WORKING_DIRECTORY"
            | "COMMENT" | "DEPFILE" | "JOB_POOL" | "VERBATIM" | "USES_TERMINAL" | "APPEND"
            | "PRE_BUILD" | "PRE_LINK" | "POST_BUILD" => {
                // Section keywords we don't model; the next keyword
                // resets the section anyway.
                section = "";
            }
            _ => match section {
                "output" => outputs.push(model.expand(arg)),
                "command" => command.push(model.expand(arg)),
                "depends" => depends.push(model.expand(arg)),
                _ => {}
            },
        }
    }
    if outputs.is_empty() && command.is_empty() {
        return None;
    }
    Some(CMakeGenerated {
        outputs,
        command,
        depends_on: depends,
        dir: dir.to_path_buf(),
    })
}

/// Evaluate an `if`/`elseif` condition argument list.
///
/// Returns `Some(true)`/`Some(false)` when the documented subset
/// decides the condition, `None` when it cannot (unknown predicates,
/// platform variables, unsupported operators). `None` makes the
/// caller collect every branch — the conservative over-approximation.
///
/// Documented subset: constants and variable truthiness per CMake's
/// rules; `NOT`; parentheses; unary tests `DEFINED`, `EXISTS`,
/// `IS_ABSOLUTE`, `IS_DIRECTORY`, `IS_SYMLINK`, `IS_READABLE`,
/// `IS_WRITABLE`, `IS_EXECUTABLE`; binary tests `STREQUAL`, `STRLESS`,
/// `STRGREATER`, `EQUAL`, `LESS`, `LESS_EQUAL`, `GREATER`,
/// `GREATER_EQUAL`, `IN_LIST`, `IS_NEWER_THAN`. Precedence follows
/// CMake: parentheses > unary tests > binary tests > `NOT` > `AND`/`OR`
/// (equal precedence, left-to-right, no short-circuit — unknowns fold
/// with three-valued logic so `false AND ?` is still `false`).
impl Processor<'_> {
    /// Evaluate an `if`/`elseif` condition argument list. See the
    /// module docs for the supported subset and the meaning of `None`.
    fn eval_condition(&self, args: &[String]) -> Option<bool> {
        // `${VAR}` expansion happens before condition parsing, matching
        // CMake's argument expansion; the expanded text is re-lexed so
        // a variable holding `A AND B` forms a compound condition.
        let text = args
            .iter()
            .map(|a| self.model.expand(a))
            .collect::<Vec<_>>()
            .join(" ");
        let toks = lex_condition(&text);
        let mut p = CondParser {
            toks: &toks,
            pos: 0,
            proc: self,
        };
        let v = p.parse_or()?;
        if p.pos != toks.len() {
            return None;
        }
        v.bool_opt(self)
    }
}

/// A parsed condition value: a definite boolean, an unknown boolean
/// (parsed but undecidable — folds through three-valued logic), or a
/// raw operand word whose meaning depends on context (truthiness for
/// logical operators, dereference for comparisons).
#[derive(Debug)]
enum CondVal {
    Bool(bool),
    Unknown,
    Word(String),
}

impl CondVal {
    /// Boolean reading as an `Option`: `Word` applies CMake
    /// truthiness rules, `Unknown` stays unknown.
    fn bool_opt(&self, proc: &Processor<'_>) -> Option<bool> {
        match self {
            CondVal::Bool(b) => Some(*b),
            CondVal::Unknown => None,
            CondVal::Word(w) => proc.truthy(w),
        }
    }
}

/// Kleene AND: `false AND ?` is still `false` (CMake does not
/// short-circuit, but the result is determined regardless).
fn k_and(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Kleene OR.
fn k_or(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

/// Lex a condition string into words and parenthesis tokens.
fn lex_condition(text: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, toks: &mut Vec<String>| {
        if !cur.is_empty() {
            toks.push(std::mem::take(cur));
        }
    };
    for ch in text.chars() {
        match ch {
            '(' | ')' => {
                flush(&mut cur, &mut toks);
                toks.push(ch.to_string());
            }
            c if c.is_whitespace() => flush(&mut cur, &mut toks),
            _ => cur.push(ch),
        }
    }
    flush(&mut cur, &mut toks);
    toks
}

struct CondParser<'p, 'a> {
    toks: &'p [String],
    pos: usize,
    proc: &'p Processor<'a>,
}

impl CondParser<'_, '_> {
    fn peek(&self) -> Option<&str> {
        self.toks.get(self.pos).map(String::as_str)
    }

    fn peek_is(&self, word: &str) -> bool {
        self.peek().is_some_and(|t| t.eq_ignore_ascii_case(word))
    }

    fn next(&mut self) -> Option<&str> {
        let t = self.toks.get(self.pos).map(String::as_str);
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    /// `expr := not (('AND'|'OR') not)*` — AND/OR share precedence,
    /// evaluated strictly left-to-right (CMake has no short-circuit
    /// and no AND-over-OR precedence); unknowns fold three-valued.
    fn parse_or(&mut self) -> Option<CondVal> {
        let mut acc = self.parse_not()?.bool_opt(self.proc);
        while self.peek_is("AND") || self.peek_is("OR") {
            let is_and = self.peek_is("AND");
            self.pos += 1;
            let rhs = self.parse_not()?.bool_opt(self.proc);
            acc = if is_and {
                k_and(acc, rhs)
            } else {
                k_or(acc, rhs)
            };
        }
        Some(match acc {
            Some(b) => CondVal::Bool(b),
            None => CondVal::Unknown,
        })
    }

    /// `not := 'NOT' not | binary` — NOT binds looser than binary
    /// tests but tighter than AND/OR.
    fn parse_not(&mut self) -> Option<CondVal> {
        if self.peek_is("NOT") {
            self.pos += 1;
            return Some(match self.parse_not()?.bool_opt(self.proc) {
                Some(b) => CondVal::Bool(!b),
                None => CondVal::Unknown,
            });
        }
        self.parse_binary()
    }

    /// `binary := unary (binop unary)?` — at most one binary
    /// operator; operands must be plain words.
    fn parse_binary(&mut self) -> Option<CondVal> {
        let left = self.parse_unary()?;
        let Some(op) = self.peek() else {
            return Some(left);
        };
        if !is_binary_op(op) {
            return Some(left);
        }
        let op = op.to_string();
        self.pos += 1;
        let right = self.parse_unary()?;
        let (CondVal::Word(l), CondVal::Word(r)) = (&left, &right) else {
            return None;
        };
        let (l, r) = (l.clone(), r.clone());
        Some(match self.proc.eval_binary(&op, &l, &r) {
            Some(b) => CondVal::Bool(b),
            None => CondVal::Unknown,
        })
    }

    /// `unary := unop WORD | primary` — unary tests bind tighter than
    /// binary tests.
    fn parse_unary(&mut self) -> Option<CondVal> {
        if let Some(op) = self.peek() {
            if is_unary_op(op) {
                let op = op.to_string();
                self.pos += 1;
                let arg = self.next()?.to_string();
                return Some(match self.proc.eval_unary(&op, &arg) {
                    Some(b) => CondVal::Bool(b),
                    None => CondVal::Unknown,
                });
            }
        }
        self.parse_primary()
    }

    /// `primary := '(' expr ')' | WORD`
    fn parse_primary(&mut self) -> Option<CondVal> {
        if self.peek() == Some("(") {
            self.pos += 1;
            let v = self.parse_or()?;
            if self.peek() != Some(")") {
                return None;
            }
            self.pos += 1;
            return Some(v);
        }
        let w = self.next()?;
        if w == "(" || w == ")" {
            return None;
        }
        Some(CondVal::Word(w.to_string()))
    }
}

/// Unary `if` tests we can decide. Others (`COMMAND`, `POLICY`,
/// `TARGET`, `TEST`, `RULE`, `DIAGNOSTIC`) are recognized but return
/// unknown.
fn is_unary_op(word: &str) -> bool {
    matches!(
        word.to_ascii_uppercase().as_str(),
        "DEFINED"
            | "EXISTS"
            | "COMMAND"
            | "POLICY"
            | "TARGET"
            | "TEST"
            | "RULE"
            | "DIAGNOSTIC"
            | "IS_ABSOLUTE"
            | "IS_DIRECTORY"
            | "IS_SYMLINK"
            | "IS_READABLE"
            | "IS_WRITABLE"
            | "IS_EXECUTABLE"
    )
}

/// Binary `if` tests we recognize. `MATCHES` and `VERSION_*` are
/// deliberately absent (no regex dependency; version comparisons are
/// unmodeled) — they make the condition unknown.
fn is_binary_op(word: &str) -> bool {
    let u = word.to_ascii_uppercase();
    u.starts_with("VERSION_")
        || matches!(
            u.as_str(),
            "STREQUAL"
                | "STRLESS"
                | "STRLESS_EQUAL"
                | "STRGREATER"
                | "STRGREATER_EQUAL"
                | "EQUAL"
                | "LESS"
                | "LESS_EQUAL"
                | "GREATER"
                | "GREATER_EQUAL"
                | "IN_LIST"
                | "IS_NEWER_THAN"
                | "MATCHES"
        )
}

impl Processor<'_> {
    /// CMake truthiness of a condition word: recognized constants and
    /// numbers first, then variable lookup. Undefined variables are
    /// false except for well-known platform/CMake built-ins, which
    /// are genuinely configuration-dependent and yield unknown.
    fn truthy(&self, word: &str) -> Option<bool> {
        if let Some(b) = const_truth(word) {
            return Some(b);
        }
        match self.model.var_value(word) {
            Some(v) => Some(const_truth(v).unwrap_or(false)),
            None => {
                if is_platform_var(word) {
                    // With a platform preset selected, platform-identity
                    // variables have definite values — an unset one is
                    // false (`if(WIN32)` on linux). Toolchain/generator
                    // variables (`MSVC`, `CMAKE_GENERATOR`, ...) stay
                    // unknown.
                    if !self.model.platform_vars.is_empty() && is_platform_identity_var(word) {
                        Some(false)
                    } else {
                        None
                    }
                } else {
                    Some(false)
                }
            }
        }
    }

    /// Resolve a comparison operand: a defined variable dereferences
    /// to its value (normal scope first, then cache); anything else is
    /// used literally (CMake behavior for `STREQUAL`-family operands).
    /// `ENV{...}`/`$ENV{...}` read the process environment;
    /// `CACHE{...}` reads the cache entry (empty when undefined).
    fn resolve_operand(&self, word: &str) -> String {
        if let Some(name) = env_ref(word) {
            return std::env::var(name).unwrap_or_default();
        }
        if let Some(name) = word
            .strip_prefix("CACHE{")
            .and_then(|s| s.strip_suffix('}'))
        {
            return self
                .model
                .cache_variables
                .get(name)
                .cloned()
                .unwrap_or_default();
        }
        self.model
            .var_value(word)
            .cloned()
            .unwrap_or_else(|| word.to_string())
    }

    /// Absolute or `dir`-relative filesystem path for an operand.
    fn resolve_path(&self, word: &str) -> PathBuf {
        let v = self.resolve_operand(word);
        let p = Path::new(&v);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.dir.join(p)
        }
    }

    /// Evaluate a unary `if` test. `None` → unknown.
    fn eval_unary(&self, op: &str, arg: &str) -> Option<bool> {
        match op.to_ascii_uppercase().as_str() {
            "DEFINED" => {
                if let Some(name) = env_ref(arg) {
                    return Some(std::env::var_os(name).is_some());
                }
                if let Some(name) = arg.strip_prefix("CACHE{").and_then(|s| s.strip_suffix('}')) {
                    return Some(self.model.cache_variables.contains_key(name));
                }
                Some(self.model.var_defined(arg))
            }
            "EXISTS" => Some(self.resolve_path(arg).try_exists().unwrap_or(false)),
            "IS_ABSOLUTE" => Some(Path::new(&self.resolve_operand(arg)).is_absolute()),
            "IS_DIRECTORY" => Some(self.resolve_path(arg).is_dir()),
            "IS_SYMLINK" => Some(
                fs::symlink_metadata(self.resolve_path(arg))
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false),
            ),
            "IS_READABLE" => Some(self.resolve_path(arg).is_file()),
            "IS_WRITABLE" => Some(self.resolve_path(arg).is_file()),
            "IS_EXECUTABLE" => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    Some(
                        fs::metadata(self.resolve_path(arg))
                            .map(|m| m.permissions().mode() & 0o111 != 0)
                            .unwrap_or(false),
                    )
                }
                #[cfg(not(unix))]
                {
                    Some(self.resolve_path(arg).is_file())
                }
            }
            // COMMAND/POLICY/TARGET/TEST/RULE/DIAGNOSTIC: unmodeled.
            _ => None,
        }
    }

    /// Evaluate a binary `if` test over raw operand words.
    /// `None` → unknown.
    fn eval_binary(&self, op: &str, left: &str, right: &str) -> Option<bool> {
        let op = op.to_ascii_uppercase();
        if op == "IN_LIST" {
            // `if(<element> IN_LIST <var>)`: the right operand names a
            // variable holding a semicolon-separated list.
            let element = self.resolve_operand(left);
            let Some(list) = self.model.var_value(right) else {
                return Some(false);
            };
            return Some(list.split(';').any(|item| item == element));
        }
        if op == "IS_NEWER_THAN" {
            let (a, b) = (self.resolve_path(left), self.resolve_path(right));
            let (ma, mb) = match (fs::metadata(&a), fs::metadata(&b)) {
                (Ok(x), Ok(y)) => (x, y),
                _ => return Some(false),
            };
            return match (ma.modified(), mb.modified()) {
                (Ok(x), Ok(y)) => Some(x > y),
                _ => None,
            };
        }
        if op == "MATCHES" || op.starts_with("VERSION_") {
            return None;
        }
        let l = self.resolve_operand(left);
        let r = self.resolve_operand(right);
        match op.as_str() {
            "STREQUAL" => Some(l == r),
            "STRLESS" => Some(l < r),
            "STRGREATER" => Some(l > r),
            "STRLESS_EQUAL" => Some(l <= r),
            "STRGREATER_EQUAL" => Some(l >= r),
            "EQUAL" | "LESS" | "LESS_EQUAL" | "GREATER" | "GREATER_EQUAL" => {
                let (a, b) = (l.trim().parse::<f64>().ok()?, r.trim().parse::<f64>().ok()?);
                Some(match op.as_str() {
                    "EQUAL" => a == b,
                    "LESS" => a < b,
                    "LESS_EQUAL" => a <= b,
                    "GREATER" => a > b,
                    _ => a >= b,
                })
            }
            _ => None,
        }
    }
}

/// CMake constant truthiness: `1`/`ON`/`YES`/`TRUE`/`Y` and nonzero
/// numbers are true; `0`/`OFF`/`NO`/`FALSE`/`N`/`IGNORE`/`NOTFOUND`,
/// the empty string, and `*-NOTFOUND` are false. Returns `None` for
/// non-constant strings (treated as variable names by callers).
/// Find the offset of the `>` closing a `$<...>` body starting at
/// `text` (which begins just after `$<`), honoring nested `$<`.
/// Returns `None` when unbalanced.
fn genex_end(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '$' if text[i..].starts_with("$<") => depth += 1,
            '>' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// Split a `$<...>` body on top-level commas (nested `$<...>` commas
/// do not split).
fn genex_args(body: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut depth = 0usize;
    let mut cur = String::new();
    for (i, c) in body.char_indices() {
        match c {
            '$' if body[i..].starts_with("$<") => {
                depth += 1;
                cur.push(c);
            }
            '>' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            ',' if depth == 0 => {
                args.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    args.push(cur);
    args
}

/// Generator-expression truthiness: CMake's false constants
/// (`""`, `0`, `false`, `no`, `off`, `n`, `ignore`, `notfound`,
/// `*-NOTFOUND`) are false; any other non-empty value is true.
fn genex_bool(s: &str) -> bool {
    let u = s.trim().to_ascii_uppercase();
    if u.is_empty() || u.ends_with("-NOTFOUND") {
        return false;
    }
    !matches!(
        u.as_str(),
        "0" | "FALSE" | "NO" | "OFF" | "N" | "IGNORE" | "NOTFOUND"
    )
}

/// Evaluate one `$<...>` body (`OP:arg,...` or bare `OP`). Returns
/// `None` for expressions that need configure/generate-time
/// knowledge (config, target, platform, ...) — the caller then
/// preserves the expression verbatim.
fn eval_genex(model: &CMakeModel, body: &str) -> Option<String> {
    let (name, rest) = match body.find(':') {
        Some(i) => (&body[..i], &body[i + 1..]),
        None => (body, ""),
    };
    let op = name.trim().to_ascii_uppercase();
    let args: Vec<String> = if rest.is_empty() && !body.contains(':') {
        Vec::new()
    } else {
        genex_args(rest)
            .into_iter()
            .map(|a| model.expand_genex(&a))
            .collect()
    };
    let truth = |i: usize| args.get(i).map(|a| genex_bool(a));
    match op.as_str() {
        "BOOL" => Some(if truth(0).unwrap_or(false) { "1" } else { "0" }.to_string()),
        "IF" => {
            let c = truth(0)?;
            let pick = if c { args.get(1) } else { args.get(2) };
            pick.cloned()
        }
        "AND" => {
            if args.iter().all(|a| genex_bool(a)) {
                Some("1".to_string())
            } else {
                Some("0".to_string())
            }
        }
        "OR" => {
            if args.iter().any(|a| genex_bool(a)) {
                Some("1".to_string())
            } else {
                Some("0".to_string())
            }
        }
        "NOT" => Some(if truth(0).unwrap_or(false) { "0" } else { "1" }.to_string()),
        "STREQUAL" | "STRLESS" | "STRGREATER" => {
            let (a, b) = (args.first()?, args.get(1)?);
            let ord = a.cmp(b);
            let r = match op.as_str() {
                "STREQUAL" => ord == std::cmp::Ordering::Equal,
                "STRLESS" => ord == std::cmp::Ordering::Less,
                _ => ord == std::cmp::Ordering::Greater,
            };
            Some(if r { "1" } else { "0" }.to_string())
        }
        "EQUAL" | "LESS" | "LESS_EQUAL" | "GREATER" | "GREATER_EQUAL" => {
            let (a, b) = (args.first()?, args.get(1)?);
            let (x, y) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
            let r = match op.as_str() {
                "EQUAL" => x == y,
                "LESS" => x < y,
                "LESS_EQUAL" => x <= y,
                "GREATER" => x > y,
                _ => x >= y,
            };
            Some(if r { "1" } else { "0" }.to_string())
        }
        "JOIN" => {
            let sep = args.get(1).cloned().unwrap_or_default();
            Some(args.first()?.split(';').collect::<Vec<_>>().join(&sep))
        }
        "LOWER_CASE" => Some(args.first()?.to_ascii_lowercase()),
        "UPPER_CASE" => Some(args.first()?.to_ascii_uppercase()),
        "REMOVE_DUPLICATES" => {
            let mut seen = HashSet::new();
            let items: Vec<&str> = args
                .first()?
                .split(';')
                .filter(|s| seen.insert(*s))
                .collect();
            Some(items.join(";"))
        }
        _ => None,
    }
}

fn const_truth(s: &str) -> Option<bool> {
    let u = s.to_ascii_uppercase();
    if u.is_empty() {
        return Some(false);
    }
    if u.ends_with("-NOTFOUND") {
        return Some(false);
    }
    match u.as_str() {
        "1" | "ON" | "YES" | "TRUE" | "Y" => return Some(true),
        "0" | "OFF" | "NO" | "FALSE" | "N" | "IGNORE" | "NOTFOUND" => return Some(false),
        _ => {}
    }
    if let Ok(n) = s.trim().parse::<f64>() {
        return Some(n != 0.0);
    }
    None
}

/// Variables whose truthiness is platform/configuration dependent —
/// undefined here means "unknown" rather than CMake's "false".
fn is_platform_var(word: &str) -> bool {
    let u = word.to_ascii_uppercase();
    u.starts_with("CMAKE_")
        || matches!(
            u.as_str(),
            "WIN32"
                | "WIN64"
                | "UNIX"
                | "APPLE"
                | "MACOSX"
                | "MSVC"
                | "MSVC_IDE"
                | "MINGW"
                | "MINGW64"
                | "CYGWIN"
                | "MSYS"
                | "EMSCRIPTEN"
                | "ANDROID"
                | "IOS"
                | "TVOS"
                | "WATCHOS"
                | "LINUX"
        )
}

/// Platform-identity variables: decided once a platform preset is
/// selected via [`CMakeModel::set_platform`] (unset ⇒ false), unlike
/// toolchain/generator variables which stay unknown. `CMAKE_HOST_*`
/// and `CMAKE_SYSTEM_NAME` are also decided (the presets always set
/// `CMAKE_SYSTEM_NAME`).
fn is_platform_identity_var(word: &str) -> bool {
    let u = word.to_ascii_uppercase();
    u.starts_with("CMAKE_HOST_")
        || u == "CMAKE_SYSTEM_NAME"
        || matches!(
            u.as_str(),
            "WIN32"
                | "WIN64"
                | "UNIX"
                | "APPLE"
                | "MACOSX"
                | "LINUX"
                | "EMSCRIPTEN"
                | "ANDROID"
                | "IOS"
                | "TVOS"
                | "WATCHOS"
        )
}

/// Extract the variable name from `ENV{name}` or `$ENV{name}`.
fn env_ref(word: &str) -> Option<&str> {
    word.strip_prefix("ENV{")
        .or_else(|| word.strip_prefix("$ENV{"))
        .and_then(|s| s.strip_suffix('}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> CMakeModel {
        parse_cmake_str(PathBuf::from("CMakeLists.txt"), src).unwrap()
    }

    #[test]
    fn parses_project_and_version() {
        let m = parse("cmake_minimum_required(VERSION 3.20)\nproject(demo C CXX)\n");
        assert_eq!(m.min_version.as_deref(), Some("3.20"));
        assert_eq!(m.project_name.as_deref(), Some("demo"));
    }

    #[test]
    fn parses_targets_and_properties() {
        let src = r#"
add_executable(app src/main.c src/util.c)
add_library(core STATIC src/core.c)
add_custom_target(docs)
target_link_libraries(app core m pthread)
target_include_directories(core PUBLIC include)
target_compile_definitions(core PRIVATE DEBUG=1)
target_sources(app src/extra.c)
"#;
        let m = parse(src);
        assert_eq!(m.targets.len(), 3);
        let app = m.target("app").unwrap();
        assert_eq!(app.kind, TargetKind::Executable);
        assert_eq!(app.sources, vec!["src/main.c", "src/util.c", "src/extra.c"]);
        assert_eq!(app.link_libraries, vec!["core", "m", "pthread"]);
        let core = m.target("core").unwrap();
        assert_eq!(core.kind, TargetKind::Library);
        assert_eq!(core.include_directories, vec!["PUBLIC", "include"]);
        assert_eq!(core.compile_definitions, vec!["PRIVATE", "DEBUG=1"]);
    }

    #[test]
    fn expands_variables() {
        let src = "set(SRC_DIR src)\nset(CFLAGS -Wall -Wextra)\nadd_executable(app ${SRC_DIR}/main.c)\ntarget_compile_options(app ${CFLAGS})\n";
        let m = parse(src);
        assert_eq!(m.expand("${SRC_DIR}/x"), "src/x");
        assert_eq!(m.expand("${MISSING}"), "");
        // target_compile_options is not modeled; CFLAGS still recorded.
        assert_eq!(m.variables.get("CFLAGS").unwrap(), "-Wall -Wextra");
    }

    #[test]
    fn parses_custom_command_outputs() {
        let src = r#"
add_custom_command(
    OUTPUT gen.rs
    COMMAND sed -e 's/x/y/' in.txt > gen.rs
    DEPENDS in.txt
)
"#;
        let m = parse(src);
        assert_eq!(m.generated.len(), 1);
        let g = &m.generated[0];
        assert_eq!(g.outputs, vec!["gen.rs"]);
        assert!(g.command.iter().any(|c| c.contains("sed")));
        assert_eq!(g.depends_on, vec!["in.txt"]);
    }

    #[test]
    fn evaluates_decidable_generator_expressions() {
        let src = r#"
set(VERBOSE ON)
add_custom_command(
    OUTPUT gen.rs
    COMMAND tool
        $<BOOL:${VERBOSE}>
        $<BOOL:0>
        $<IF:0,yes,no>
        $<IF:$<BOOL:1>,t,f>
        $<AND:1,ON,true>
        $<OR:0,false,YES>
        $<NOT:OFF>
        $<STREQUAL:foo,foo>
        $<STREQUAL:foo,bar>
        $<EQUAL:2,2>
        $<LESS:1,2>
        $<JOIN:a;b;c,->
        $<LOWER_CASE:AbC>
        $<UPPER_CASE:aBc>
        $<REMOVE_DUPLICATES:x;y;x;z>
        $<CONFIG:Debug>
        $<TARGET_FILE:tgt>
)
"#;
        let m = parse(src);
        let cmd = &m.generated[0].command;
        // `tool` then the evaluated expressions; `$<CONFIG:Debug>`
        // and `$<TARGET_FILE:tgt>` stay verbatim (generate-time).
        let expected = vec![
            "tool",
            "1",
            "0",
            "no",
            "t",
            "1",
            "1",
            "1",
            "1",
            "0",
            "1",
            "1",
            "a-b-c",
            "abc",
            "ABC",
            "x;y;z",
            "$<CONFIG:Debug>",
            "$<TARGET_FILE:tgt>",
        ];
        assert_eq!(cmd, &expected);
    }

    #[test]
    fn generator_expressions_in_set_values() {
        let src = "set(MSG $<UPPER_CASE:hi>-$<STREQUAL:a,a>)\nset(PLAIN pre$<BOOL:1>post)\n";
        let m = parse(src);
        assert_eq!(m.variables.get("MSG").unwrap(), "HI-1");
        assert_eq!(m.variables.get("PLAIN").unwrap(), "pre1post");
    }

    #[test]
    fn handles_nested_parens_quotes_and_comments() {
        let src = "project(x) # comment\nset(NESTED \"a(b)c\")\nset(FOO ON)\nif(FOO)\nadd_executable(a src/a.c)\nendif()\n";
        let m = parse(src);
        assert_eq!(m.project_name.as_deref(), Some("x"));
        assert_eq!(m.variables.get("NESTED").unwrap(), "a(b)c");
        assert!(m.target("a").is_some());
    }

    #[test]
    fn records_include_and_subdirectory_refs() {
        let src = r#"
set(MOD_DIR cmake)
include(${MOD_DIR}/helpers.cmake)
include("optional/thing.cmake" OPTIONAL)
add_subdirectory(src)
add_subdirectory(tests EXCLUDE_FROM_ALL)
"#;
        let m = parse(src);
        assert_eq!(
            m.includes,
            vec!["cmake/helpers.cmake", "optional/thing.cmake"]
        );
        assert_eq!(m.subdirectories, vec!["src", "tests"]);
    }

    #[test]
    fn ignores_unknown_commands() {
        let m = parse("include(other.cmake)\nadd_executable(a x.c)\nmessage(STATUS hi)\n");
        assert_eq!(m.targets.len(), 1);
        assert_eq!(m.includes, vec!["other.cmake"]);
    }

    #[test]
    fn unbalanced_parens_is_error() {
        assert!(parse_cmake_str(PathBuf::from("t"), "project(x\n").is_err());
    }

    fn temp_project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-cmake-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn follows_include_and_subdirectory_files() {
        let dir = temp_project("follow");
        fs::create_dir_all(dir.join("cmake")).unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(
            dir.join("cmake/helpers.cmake"),
            "set(HELPER_VAR yes)\nadd_library(helper src/helper.c)\n",
        )
        .unwrap();
        fs::write(
            dir.join("sub/CMakeLists.txt"),
            "add_executable(tool src/tool.c)\nset(SUB_VAR 1)\n",
        )
        .unwrap();
        let main = dir.join("CMakeLists.txt");
        fs::write(
            &main,
            "cmake_minimum_required(VERSION 3.20)\nproject(demo)\nset(BASE src)\ninclude(cmake/helpers.cmake)\nadd_subdirectory(sub)\nadd_executable(app ${BASE}/main.c)\n",
        )
        .unwrap();

        let m = parse_cmake(&main).unwrap();
        // Targets and variables from followed files merge into the model.
        assert!(m.target("app").is_some());
        assert!(m.target("helper").is_some());
        assert!(m.target("tool").is_some());
        assert_eq!(m.variables.get("HELPER_VAR").unwrap(), "yes");
        // Subdirectory variables are scope-isolated: SUB_VAR set in
        // sub/CMakeLists.txt does not leak into the parent scope.
        assert!(!m.variables.contains_key("SUB_VAR"));
        // References are still recorded for reporting.
        assert_eq!(m.includes, vec!["cmake/helpers.cmake"]);
        assert_eq!(m.subdirectories, vec!["sub"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn include_cycle_terminates() {
        let dir = temp_project("cycle");
        fs::write(dir.join("a.cmake"), "set(A 1)\ninclude(b.cmake)\n").unwrap();
        fs::write(dir.join("b.cmake"), "set(B 2)\ninclude(a.cmake)\n").unwrap();
        let main = dir.join("CMakeLists.txt");
        fs::write(&main, "project(x)\ninclude(a.cmake)\n").unwrap();
        let m = parse_cmake(&main).unwrap();
        assert_eq!(m.variables.get("A").unwrap(), "1");
        assert_eq!(m.variables.get("B").unwrap(), "2");
        // a.cmake is included once from main and once from b.cmake, but
        // processed only once.
        assert_eq!(m.includes.iter().filter(|i| *i == "a.cmake").count(), 2);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn include_searches_cmake_module_path() {
        let dir = temp_project("module-path");
        fs::create_dir_all(dir.join("cmake")).unwrap();
        fs::create_dir_all(dir.join("modules")).unwrap();
        // helpers.cmake exists only under cmake/, reached via
        // CMAKE_MODULE_PATH rather than the including dir.
        fs::write(dir.join("cmake/helpers.cmake"), "set(HELPER yes)\n").unwrap();
        // Local resolution wins over CMAKE_MODULE_PATH.
        fs::write(dir.join("local.cmake"), "set(LOCAL yes)\n").unwrap();
        fs::write(dir.join("cmake/local.cmake"), "set(WRONG yes)\n").unwrap();
        let main = dir.join("CMakeLists.txt");
        fs::write(
            &main,
            "project(x)\nset(CMAKE_MODULE_PATH cmake)\ninclude(helpers.cmake)\nlist(APPEND CMAKE_MODULE_PATH modules)\ninclude(local.cmake)\n",
        )
        .unwrap();

        let m = parse_cmake(&main).unwrap();
        assert_eq!(m.variables.get("HELPER").unwrap(), "yes");
        // include() found ./local.cmake first; the module-path copy
        // was never processed.
        assert_eq!(m.variables.get("LOCAL").unwrap(), "yes");
        assert!(!m.variables.contains_key("WRONG"));
        assert_eq!(
            m.variables.get("CMAKE_MODULE_PATH").unwrap(),
            "cmake;modules"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unresolvable_include_is_recorded_not_followed() {
        let dir = temp_project("missing");
        let main = dir.join("CMakeLists.txt");
        fs::write(
            &main,
            "project(x)\ninclude(FindFoo)\ninclude(no/such/file.cmake)\n",
        )
        .unwrap();
        let m = parse_cmake(&main).unwrap();
        assert_eq!(m.includes, vec!["FindFoo", "no/such/file.cmake"]);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn if_else_selects_taken_branch() {
        let m = parse(
            "set(FLAG ON)\nif(FLAG)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_none());
    }

    #[test]
    fn if_false_skips_to_else() {
        let m = parse(
            "set(FLAG OFF)\nif(FLAG)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_none());
        assert!(m.target("b").is_some());
    }

    #[test]
    fn elseif_chain_picks_first_true() {
        let m = parse(
            "set(MODE fast)\nif(MODE STREQUAL slow)\nadd_executable(a a.c)\nelseif(MODE STREQUAL fast)\nadd_executable(b b.c)\nelse()\nadd_executable(c c.c)\nendif()\n",
        );
        assert!(m.target("a").is_none());
        assert!(m.target("b").is_some());
        assert!(m.target("c").is_none());
    }

    #[test]
    fn unknown_condition_collects_all_branches() {
        // COMMAND is recognized but unmodeled → unknown → every
        // branch's commands are collected (over-approximation).
        let m = parse(
            "if(COMMAND some_tool)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_some());
    }

    #[test]
    fn compound_conditions_and_not_defined() {
        let m = parse(
            "set(A ON)\nset(B OFF)\nif(A AND NOT B)\nadd_executable(t t.c)\nendif()\nif(NOT DEFINED C)\nadd_executable(u u.c)\nendif()\nif((A OR B) AND DEFINED A)\nadd_executable(v v.c)\nendif()\n",
        );
        assert!(m.target("t").is_some());
        assert!(m.target("u").is_some());
        assert!(m.target("v").is_some());
    }

    #[test]
    fn and_or_left_to_right_without_short_circuit() {
        // CMake gives AND/OR equal precedence, left-to-right:
        // `ON OR OFF AND OFF` is `(ON OR OFF) AND OFF` → false.
        let m = parse(
            "if(ON OR OFF AND OFF)\nadd_executable(a a.c)\nendif()\nif(OFF AND COMMAND x OR ON)\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_none());
        // `(OFF AND ?) OR ON` → `? OR ON`... left-to-right: OFF AND
        // unknown → false; false OR ON → true.
        assert!(m.target("b").is_some());
    }

    #[test]
    fn three_valued_logic_folds_unknowns() {
        // `OFF AND <unknown>` is definitely false even though the
        // right side cannot be decided.
        let m = parse(
            "if(OFF AND COMMAND missing)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_none());
        assert!(m.target("b").is_some());
    }

    #[test]
    fn platform_variables_are_unknown() {
        // WIN32 is platform-dependent: unknown → both branches kept.
        let m = parse("if(WIN32)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n");
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_some());
    }

    #[test]
    fn platform_preset_decides_conditions() {
        // Presets must be applied before command processing (as
        // `parse_cmake_with_platform` does) — `if(WIN32)` then keeps
        // only the taken arm.
        let src = "if(WIN32)\nadd_executable(a a.c)\nelse()\nadd_executable(b b.c)\nendif()\n";
        let cmds = commands(src).unwrap();

        let mut win = CMakeModel::empty(PathBuf::from("CMakeLists.txt"));
        win.set_platform("windows");
        assert_eq!(win.var_value("WIN32").map(String::as_str), Some("TRUE"));
        assert_eq!(win.var_value("UNIX"), None);
        let mut visited = HashSet::new();
        Processor {
            model: &mut win,
            dir: PathBuf::from("."),
            scope_dir: PathBuf::new(),
            visited: &mut visited,
            parent_writes: None,
            follow_files: false,
            depth: 0,
        }
        .process_commands(&cmds)
        .unwrap();
        assert!(win.target("a").is_some());
        assert!(win.target("b").is_none());

        // Linux: UNIX/LINUX true, WIN32/APPLE false → else arm only.
        let mut lin = CMakeModel::empty(PathBuf::from("CMakeLists.txt"));
        lin.set_platform("linux");
        Processor {
            model: &mut lin,
            dir: PathBuf::from("."),
            scope_dir: PathBuf::new(),
            visited: &mut visited,
            parent_writes: None,
            follow_files: false,
            depth: 0,
        }
        .process_commands(&cmds)
        .unwrap();
        assert!(lin.target("a").is_none());
        assert!(lin.target("b").is_some());
    }

    #[test]
    fn option_creates_cache_entry_only_when_undefined() {
        let m = parse(
            "option(BUILD_TESTS \"build tests\" ON)\noption(BUILD_TESTS \"again\" OFF)\nset(PRESET OFF)\noption(PRESET \"doc\" ON)\n",
        );
        // option() writes a cache entry; a normal variable of the same
        // name counts as defined and blocks it.
        assert_eq!(m.cache_variables.get("BUILD_TESTS").unwrap(), "ON");
        assert!(!m.cache_variables.contains_key("PRESET"));
        assert_eq!(m.variables.get("PRESET").unwrap(), "OFF");
        assert_eq!(m.expand("${BUILD_TESTS}"), "ON");
    }

    #[test]
    fn cache_variables_are_global_and_shadowed() {
        let m = parse(
            "set(BUILD_SHARED_LIBS ON CACHE BOOL \"shared?\")\nset(VERBOSE OFF CACHE STRING \"v\")\nset(VERBOSE ON)\nif(BUILD_SHARED_LIBS)\nadd_executable(a a.c)\nendif()\n",
        );
        // CACHE writes land in the global cache map, not `variables`.
        assert_eq!(m.cache_variables.get("BUILD_SHARED_LIBS").unwrap(), "ON");
        assert!(!m.variables.contains_key("BUILD_SHARED_LIBS"));
        // A normal set() shadows the cache entry for expansion.
        assert_eq!(m.variables.get("VERBOSE").unwrap(), "ON");
        assert_eq!(m.expand("${VERBOSE}"), "ON");
        // Cache entries still drive conditions via the fallback lookup.
        assert!(m.target("a").is_some());
    }

    #[test]
    fn cache_set_without_force_keeps_existing_entry() {
        let m = parse(
            "set(MODE fast CACHE STRING \"mode\")\nset(MODE slow CACHE STRING \"mode\")\nset(MODE fast CACHE STRING \"mode\" FORCE)\nset(OTHER x INTERNAL \"doc\")\n",
        );
        // First write wins without FORCE; FORCE overwrites; INTERNAL is
        // also a cache write.
        assert_eq!(m.cache_variables.get("MODE").unwrap(), "fast");
        assert_eq!(m.cache_variables.get("OTHER").unwrap(), "x");
    }

    #[test]
    fn unset_scopes_reveal_or_remove_entries() {
        let m = parse(
            "set(V cache-val CACHE STRING \"doc\")\nset(V normal-val)\nset(W only-cache CACHE STRING \"doc\")\nunset(V)\nset(X x CACHE STRING \"doc\")\nset(Y y CACHE STRING \"doc\")\nunset(X CACHE)\n",
        );
        // unset(V) removes the normal variable, revealing the cache.
        assert!(!m.variables.contains_key("V"));
        assert_eq!(m.expand("${V}"), "cache-val");
        // W keeps only its cache entry.
        assert_eq!(m.expand("${W}"), "only-cache");
        // unset(X CACHE) removes the cache entry entirely.
        assert!(!m.cache_variables.contains_key("X"));
        assert_eq!(m.expand("${X}"), "");
        assert_eq!(m.expand("${Y}"), "y");
    }

    #[test]
    fn defined_checks_both_scopes_and_cache_brace() {
        let m = parse(
            "set(CV cv CACHE STRING \"doc\")\nset(NV nv)\nif(DEFINED CV)\nadd_executable(a a.c)\nendif()\nif(DEFINED CACHE{CV})\nadd_executable(b b.c)\nendif()\nif(DEFINED CACHE{NV})\nadd_executable(c c.c)\nendif()\nif(DEFINED MISSING)\nadd_executable(d d.c)\nendif()\n",
        );
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_some());
        assert!(m.target("c").is_none());
        assert!(m.target("d").is_none());
    }

    #[test]
    fn cache_entries_visible_in_subdirectories_and_persist() {
        let dir = temp_project("cache-scope");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(
            dir.join("sub/CMakeLists.txt"),
            "if(DEFINED CACHE{FEATURE_X})\nadd_executable(subexe s.c)\nendif()\nset(FEATURE_X sub-write CACHE STRING \"doc\" FORCE)\n",
        )
        .unwrap();
        let main = dir.join("CMakeLists.txt");
        fs::write(
            &main,
            "project(x)\nset(FEATURE_X root-val CACHE STRING \"doc\")\nadd_subdirectory(sub)\nset(AFTER ${FEATURE_X})\n",
        )
        .unwrap();
        let m = parse_cmake(&main).unwrap();
        // The child's FORCE cache write is global: it overwrites the
        // parent's entry and is visible after the subdirectory returns.
        assert_eq!(m.cache_variables.get("FEATURE_X").unwrap(), "sub-write");
        assert_eq!(m.expand("${FEATURE_X}"), "sub-write");
        assert_eq!(m.variables.get("AFTER").unwrap(), "sub-write");
        assert!(m.target("subexe").is_some());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn subdirectory_scope_inherits_and_parent_scope_writes_back() {
        let dir = temp_project("scope");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(
            dir.join("sub/CMakeLists.txt"),
            "set(CHILD_VAR child)\nset(PARENT_VAR parent-write PARENT_SCOPE)\nadd_executable(tool t.c)\n",
        )
        .unwrap();
        let main = dir.join("CMakeLists.txt");
        fs::write(
            &main,
            "project(x)\nset(INHERITED yes)\nadd_subdirectory(sub)\nset(AFTER ${CHILD_VAR}x)\n",
        )
        .unwrap();
        let m = parse_cmake(&main).unwrap();
        // Child target is visible; child-local variable is not.
        assert!(m.target("tool").is_some());
        assert!(!m.variables.contains_key("CHILD_VAR"));
        // ${CHILD_VAR} expanded empty in the parent → "x".
        assert_eq!(m.variables.get("AFTER").unwrap(), "x");
        // PARENT_SCOPE write landed in the parent scope.
        assert_eq!(m.variables.get("PARENT_VAR").unwrap(), "parent-write");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn return_stops_file_processing() {
        let m = parse("add_executable(a a.c)\nreturn()\nadd_executable(b b.c)\n");
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_none());
        // return() inside a taken if-branch also stops the file.
        let m2 = parse("if(ON)\nreturn()\nendif()\nadd_executable(c c.c)\n");
        assert!(m2.target("c").is_none());
    }

    #[test]
    fn nested_if_inside_branch() {
        let m = parse(
            "set(X 1)\nif(X)\nif(NOT DEFINED Y)\nadd_executable(a a.c)\nendif()\nelse()\nadd_executable(b b.c)\nendif()\n",
        );
        assert!(m.target("a").is_some());
        assert!(m.target("b").is_none());
    }

    #[test]
    fn include_chain_depth_is_bounded() {
        // A chain of distinct `include()`s deeper than
        // MAX_INCLUDE_DEPTH must error rather than recurse until the
        // stack overflows (roadmap 4.4 input hardening).
        let dir =
            std::env::temp_dir().join(format!("strata-cmake-include-depth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let n = MAX_INCLUDE_DEPTH + 5;
        for i in 0..n {
            let text = if i + 1 < n {
                format!("include(inc{}.cmake)\n", i + 1)
            } else {
                String::new()
            };
            std::fs::write(dir.join(format!("inc{i}.cmake")), text).unwrap();
        }
        let err = parse_cmake(&dir.join("inc0.cmake")).unwrap_err();
        assert!(matches!(err, CMakeError::Io(_)), "{err:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
