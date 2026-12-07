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
//! - `if`/`else`/`endif`, `foreach`, `function`/`macro` blocks are
//!   processed transparently: every branch's commands are collected
//!   (an over-approximation — CMake configure-time evaluation is not
//!   modeled).
//! - Generator expressions (`$<...>`), lists with `;` separators are
//!   preserved as single strings; `ENV{...}` references are left
//!   unexpanded.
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
//!   Directory scopes are not modeled: subdirectory contents
//!   merge into the parent's variable/target namespace (an
//!   over-approximation, consistent with `if`/`foreach` handling).
//! - Unknown commands are ignored.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A CMake build target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CMakeTarget {
    pub name: String,
    pub kind: TargetKind,
    /// Source files and other arguments as written.
    pub sources: Vec<String>,
    pub link_libraries: Vec<String>,
    pub include_directories: Vec<String>,
    pub compile_definitions: Vec<String>,
}

/// Kind of CMake target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CMakeGenerated {
    /// Declared OUTPUT path(s), first entry is the primary output.
    pub outputs: Vec<String>,
    /// COMMAND arguments as written (unexpanded `${VAR}` resolved).
    pub command: Vec<String>,
    /// DEPENDS paths.
    pub depends_on: Vec<String>,
}

/// A parsed CMake project model.
#[derive(Debug, Clone)]
pub struct CMakeModel {
    pub manifest: PathBuf,
    pub min_version: Option<String>,
    pub project_name: Option<String>,
    /// `set()` variables (last write wins), `${VAR}`-expanded values.
    pub variables: BTreeMap<String, String>,
    /// Targets in declaration order.
    pub targets: Vec<CMakeTarget>,
    pub generated: Vec<CMakeGenerated>,
    /// `include()` file arguments, `${VAR}`-expanded, in order.
    pub includes: Vec<String>,
    /// `add_subdirectory()` directory arguments, `${VAR}`-expanded,
    /// in order.
    pub subdirectories: Vec<String>,
}

impl CMakeModel {
    fn empty(manifest: PathBuf) -> Self {
        CMakeModel {
            manifest,
            min_version: None,
            project_name: None,
            variables: BTreeMap::new(),
            targets: Vec::new(),
            generated: Vec::new(),
            includes: Vec::new(),
            subdirectories: Vec::new(),
        }
    }

    /// Expand `${VAR}` references in `text` using model variables.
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
                    out.push_str(&self.variables.get(name).cloned().unwrap_or_default());
                }
                rest = &after[end + 1..];
            } else {
                out.push_str(&rest[start..]);
                return out;
            }
        }
        out.push_str(rest);
        out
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
    let mut model = CMakeModel::empty(path.to_path_buf());
    let mut visited = HashSet::new();
    process_file(path, &mut model, &mut visited)?;
    Ok(model)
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
    let canon = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canon) {
        return Ok(());
    }
    let text = fs::read_to_string(path)?;
    let dir = path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    for cmd in commands(&text)? {
        apply_command(model, &cmd.name, &cmd.args);
        match cmd.name.as_str() {
            "include" => {
                if let Some(f) = cmd.args.first() {
                    follow_include(model, &dir, f, visited)?;
                }
            }
            "add_subdirectory" => {
                if let Some(d) = cmd.args.first() {
                    follow_subdirectory(model, &dir, d, visited)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Follow an `include(file)` reference. Resolution order matches
/// CMake: the including file's directory first, then each entry of
/// `CMAKE_MODULE_PATH` (semicolon-separated; relative entries resolve
/// against the including file's directory). The first match wins.
fn follow_include(
    model: &mut CMakeModel,
    dir: &Path,
    arg: &str,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), CMakeError> {
    let expanded = model.expand(arg);
    let candidate = dir.join(&expanded);
    if candidate.is_file() {
        return process_file(&candidate, model, visited);
    }
    let module_path = model.variables.get("CMAKE_MODULE_PATH").cloned();
    if let Some(module_path) = module_path {
        for entry in module_path.split(';').filter(|e| !e.is_empty()) {
            let candidate = dir.join(entry).join(&expanded);
            if candidate.is_file() {
                return process_file(&candidate, model, visited);
            }
        }
    }
    Ok(())
}

/// Follow an `add_subdirectory(dir)` reference when
/// `<dir>/CMakeLists.txt` exists.
fn follow_subdirectory(
    model: &mut CMakeModel,
    dir: &Path,
    arg: &str,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), CMakeError> {
    let expanded = model.expand(arg);
    let candidate = dir.join(&expanded).join("CMakeLists.txt");
    if candidate.is_file() {
        process_file(&candidate, model, visited)?;
    }
    Ok(())
}

/// Parse in-memory CMake source without following file references
/// (no filesystem context for resolution).
pub fn parse_cmake_str(path: PathBuf, text: &str) -> Result<CMakeModel, CMakeError> {
    let mut model = CMakeModel::empty(path);
    for cmd in commands(text)? {
        apply_command(&mut model, &cmd.name, &cmd.args);
    }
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

/// Apply one command to the model. Unknown commands are ignored.
fn apply_command(model: &mut CMakeModel, name: &str, args: &[String]) {
    match name {
        "cmake_minimum_required" => {
            if let Some(i) = args.iter().position(|a| a == "VERSION") {
                model.min_version = args.get(i + 1).cloned();
            }
        }
        "project" => {
            if model.project_name.is_none() {
                if let Some(n) = args.first() {
                    model.project_name = Some(n.clone());
                }
            }
        }
        "set" => {
            if args.len() >= 2 {
                let value = args[1..]
                    .iter()
                    .take_while(|a| *a != "CACHE" && *a != "PARENT_SCOPE" && *a != "INTERNAL")
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ");
                let expanded = model.expand(&value);
                model.variables.insert(args[0].clone(), expanded);
            }
        }
        "add_executable" | "add_library" | "add_custom_target" => {
            if let Some(t) = make_target(name, args) {
                model.targets.push(t);
            }
        }
        "target_link_libraries"
        | "target_include_directories"
        | "target_compile_definitions"
        | "target_sources" => {
            if let Some(tname) = args.first() {
                if let Some(target) = model.targets.iter_mut().find(|t| &t.name == tname) {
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
            if let Some(g) = parse_custom_command(model, args) {
                model.generated.push(g);
            }
        }
        "include" => {
            if let Some(f) = args.first() {
                let expanded = model.expand(f);
                model.includes.push(expanded);
            }
        }
        "list" => {
            // `list(APPEND var items...)` is the common way to build
            // semicolon-separated variables such as CMAKE_MODULE_PATH.
            if args.len() >= 3 && args[0].eq_ignore_ascii_case("APPEND") {
                let items = args[2..]
                    .iter()
                    .map(|a| model.expand(a))
                    .collect::<Vec<_>>()
                    .join(";");
                let entry = model.variables.entry(args[1].clone()).or_default();
                if !entry.is_empty() && !items.is_empty() {
                    entry.push(';');
                }
                entry.push_str(&items);
            }
        }
        "add_subdirectory" => {
            if let Some(d) = args.first() {
                let expanded = model.expand(d);
                model.subdirectories.push(expanded);
            }
        }
        _ => {}
    }
}

fn make_target(cmd: &str, args: &[String]) -> Option<CMakeTarget> {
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
    })
}

/// Parse `add_custom_command(OUTPUT ... COMMAND ... DEPENDS ...)`.
/// Keyword sections split the argument list.
fn parse_custom_command(model: &CMakeModel, args: &[String]) -> Option<CMakeGenerated> {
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
    })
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
    fn handles_nested_parens_quotes_and_comments() {
        let src = "project(x) # comment\nset(NESTED \"a(b)c\")\nif(FOO)\nadd_executable(a src/a.c)\nendif()\n";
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
        assert_eq!(m.variables.get("SUB_VAR").unwrap(), "1");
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
}
