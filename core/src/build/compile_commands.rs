//! compile_commands.json database parsing (roadmap item 2B/B2).
//!
//! `compile_commands.json` is the highest-value portable build evidence
//! for C/C++ projects: it records the exact compiler invocation for
//! every translation unit, including flags, include paths, defines,
//! and the language standard. This module parses and normalizes the
//! database into a [`CompileDatabase`].
//!
//! # Documented subset and approximations
//!
//! - Standard `serde_json` parsing; the file must be a JSON array of
//!   entry objects. Unknown keys are ignored; entries missing `file`
//!   or with neither `arguments` nor `command` are skipped and
//!   counted in [`CompileDatabase::skipped_entries`].
//! - `arguments` (array of strings) is preferred; the deprecated
//!   `command` string form is split with a small POSIX-ish shell
//!   splitter (single/double quotes, backslash escapes). The splitter
//!   does not perform variable expansion, globbing, or redirection —
//!   it only tokenizes.
//! - `directory` defaults to the database file's parent directory
//!   when absent, and relative directories are resolved against it.
//!   `file` is kept as written; [`CompileEntry::resolved_file`]
//!   joins it to `directory` when relative.
//! - Flag extraction covers a documented subset: `-D` defines,
//!   `-I`/`-isystem`/`-iquote` include directories (joined or
//!   separate-argument forms), and `-std=`/`-std`. All other
//!   arguments are preserved verbatim in [`CompileEntry::arguments`]
//!   but not interpreted.
//! - Multiple entries for the same `file` are distinct translation
//!   units/configurations (e.g. different `-D` sets); they are all
//!   retained, in file order.

use serde::Serialize;
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A normalized compile_commands.json database.
#[derive(Debug, Clone, Serialize)]
pub struct CompileDatabase {
    /// Path of the compile_commands.json file this model was parsed
    /// from.
    pub database: PathBuf,
    /// Entries in file order.
    pub entries: Vec<CompileEntry>,
    /// Entries skipped because they lacked `file` or both
    /// `arguments` and `command`.
    pub skipped_entries: usize,
}

/// One translation-unit compile invocation.
#[derive(Debug, Clone, Serialize)]
pub struct CompileEntry {
    /// Working directory for the invocation, resolved to an
    /// absolute-ish path (relative `directory` values are joined to
    /// the database's parent directory).
    pub directory: PathBuf,
    /// The `file` field exactly as written in the entry.
    pub file: PathBuf,
    /// Full compiler argv: `arguments` verbatim, or the tokenized
    /// `command` string (compiler name + flags + inputs).
    pub arguments: Vec<String>,
    /// The `output` field when present (as written).
    pub output: Option<PathBuf>,
    /// `-D` defines found in the arguments (deduplicated, sorted).
    pub defines: Vec<String>,
    /// `-I`/`-isystem`/`-iquote` directory arguments, in argv order.
    /// Values are the raw strings as written (not resolved).
    pub include_dirs: Vec<String>,
    /// `-std=`/`-std` language-standard value when present.
    pub std: Option<String>,
}

impl CompileEntry {
    /// The source file path resolved against `directory` when `file`
    /// is relative.
    pub fn resolved_file(&self) -> PathBuf {
        if self.file.is_absolute() {
            self.file.clone()
        } else {
            self.directory.join(&self.file)
        }
    }

    /// The `output` path resolved against `directory` when relative.
    pub fn resolved_output(&self) -> Option<PathBuf> {
        self.output.as_ref().map(|o| {
            if o.is_absolute() {
                o.clone()
            } else {
                self.directory.join(o)
            }
        })
    }

    /// argv[0] — the compiler/driver name, when present.
    pub fn compiler(&self) -> Option<&str> {
        self.arguments.first().map(String::as_str)
    }
}

/// Parse a compile_commands.json file into a [`CompileDatabase`].
pub fn parse_compile_commands(path: &Path) -> io::Result<CompileDatabase> {
    let text = fs::read_to_string(path)?;
    parse_compile_commands_str(path, &text)
}

/// Parse compile_commands.json content already in memory (used by
/// tests).
pub fn parse_compile_commands_str(path: &Path, text: &str) -> io::Result<CompileDatabase> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(text).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid compile_commands.json: {e}"),
        )
    })?;
    // The top level must be an array of objects; serde_json will have
    // failed above for non-arrays.
    let base_dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut db = CompileDatabase {
        database: path.to_path_buf(),
        entries: Vec::new(),
        skipped_entries: 0,
    };
    for value in entries {
        match parse_entry(&base_dir, &value) {
            Some(entry) => db.entries.push(entry),
            None => db.skipped_entries += 1,
        }
    }
    Ok(db)
}

/// Locate a compile_commands.json database for `path`.
///
/// If `path` is a file it is used directly (the name need not be
/// `compile_commands.json`). If `path` is a directory, the standard
/// locations are probed in order: `compile_commands.json` in the
/// directory itself, then `build/compile_commands.json`. Returns
/// `None` when no database is found.
pub fn find_compile_commands(path: &Path) -> Option<PathBuf> {
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    [
        path.join("compile_commands.json"),
        path.join("build").join("compile_commands.json"),
    ]
    .into_iter()
    .find(|c| c.is_file())
}

fn parse_entry(base_dir: &Path, value: &serde_json::Value) -> Option<CompileEntry> {
    let obj = value.as_object()?;
    let file = obj.get("file")?.as_str()?;

    // `arguments` is preferred over the deprecated `command` string.
    let arguments = if let Some(args) = obj.get("arguments").and_then(|a| a.as_array()) {
        args.iter()
            .filter_map(|a| a.as_str().map(str::to_string))
            .collect::<Vec<String>>()
    } else {
        split_command(obj.get("command")?.as_str()?)
    };
    if arguments.is_empty() {
        return None;
    }

    let directory = obj
        .get("directory")
        .and_then(|d| d.as_str())
        .map(PathBuf::from)
        .map(|d| if d.is_absolute() { d } else { base_dir.join(d) })
        .unwrap_or_else(|| base_dir.to_path_buf());

    let output = obj
        .get("output")
        .and_then(|o| o.as_str())
        .map(PathBuf::from);

    let mut defines = BTreeSet::new();
    let mut include_dirs: Vec<String> = Vec::new();
    let mut std = None;
    extract_flags(&arguments, &mut defines, &mut include_dirs, &mut std);

    Some(CompileEntry {
        directory,
        file: PathBuf::from(file),
        arguments,
        output,
        defines: defines.into_iter().collect(),
        include_dirs,
        std,
    })
}

/// Extract the documented flag subset from compiler argv.
///
/// Handles both joined (`-DFOO`, `-Iinc`, `-std=c11`) and
/// separate-argument (`-D FOO`, `-I inc`, `-isystem inc`,
/// `-std c11`) forms.
fn extract_flags(
    arguments: &[String],
    defines: &mut BTreeSet<String>,
    include_dirs: &mut Vec<String>,
    std: &mut Option<String>,
) {
    let mut i = 1; // skip argv[0]
    while i < arguments.len() {
        let arg = &arguments[i];
        if arg == "-D" || arg == "-I" || arg == "-U" || arg == "-isystem" || arg == "-iquote" {
            if let Some(value) = arguments.get(i + 1) {
                match arg.as_str() {
                    "-D" => {
                        defines.insert(value.clone());
                    }
                    "-U" => {}
                    _ => {
                        if !include_dirs.contains(value) {
                            include_dirs.push(value.clone());
                        }
                    }
                }
                i += 1;
            }
        } else if let Some(def) = arg.strip_prefix("-D") {
            defines.insert(def.to_string());
        } else if let Some(dir) = arg.strip_prefix("-I") {
            if !dir.is_empty() && !include_dirs.contains(&dir.to_string()) {
                include_dirs.push(dir.to_string());
            }
        } else if let Some(value) = arg.strip_prefix("-std=") {
            std.get_or_insert_with(|| value.to_string());
        } else if arg == "-std" {
            if let Some(value) = arguments.get(i + 1) {
                std.get_or_insert_with(|| value.clone());
                i += 1;
            }
        }
        i += 1;
    }
}

/// Split a `command` string into argv tokens.
///
/// Handles whitespace separation, single quotes (literal), double
/// quotes (with `\"`/`\\` escapes), and backslash escapes outside
/// quotes. An unterminated quote consumes the rest of the string.
/// No variable expansion, globbing, or redirection is performed.
pub fn split_command(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            '\'' => {
                has_token = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    current.push(c);
                }
            }
            '"' => {
                has_token = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => {
                            if let Some(next) = chars.next() {
                                current.push(next);
                            }
                        }
                        _ => current.push(c),
                    }
                }
            }
            '\\' => {
                has_token = true;
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            _ => {
                has_token = true;
                current.push(c);
            }
        }
    }
    if has_token {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        {
            "directory": "/build",
            "file": "src/main.c",
            "command": "gcc -DFOO=1 -Iinc -std=c11 -o main.o -c src/main.c",
            "output": "main.o"
        },
        {
            "directory": "/build",
            "arguments": ["clang", "-I", "inc space", "-isystem", "/sys", "-UDEBUG", "-O2", "-c", "src/util.c"],
            "file": "src/util.c"
        },
        {
            "directory": "/build",
            "file": "src/bad.c"
        },
        {
            "file": "/abs/path.c",
            "arguments": ["cc", "-std=c++17", "-x", "c++", "-c", "/abs/path.cpp"],
            "output": "/abs/path.o"
        }
    ]"#;

    #[test]
    fn parses_arguments_and_command_forms() {
        let db = parse_compile_commands_str(Path::new("/proj/build/compile_commands.json"), SAMPLE)
            .unwrap();
        assert_eq!(db.entries.len(), 3);
        assert_eq!(db.skipped_entries, 1);

        let e0 = &db.entries[0];
        assert_eq!(e0.compiler(), Some("gcc"));
        assert_eq!(e0.directory, PathBuf::from("/build"));
        assert_eq!(e0.resolved_file(), PathBuf::from("/build/src/main.c"));
        assert_eq!(e0.resolved_output(), Some(PathBuf::from("/build/main.o")));
        assert_eq!(e0.defines, vec!["FOO=1".to_string()]);
        assert_eq!(e0.include_dirs, vec!["inc".to_string()]);
        assert_eq!(e0.std.as_deref(), Some("c11"));

        let e1 = &db.entries[1];
        assert_eq!(e1.compiler(), Some("clang"));
        assert_eq!(
            e1.include_dirs,
            vec!["inc space".to_string(), "/sys".to_string()]
        );
        assert_eq!(e1.defines, Vec::<String>::new());
        assert_eq!(e1.std, None);
        assert_eq!(e1.resolved_file(), PathBuf::from("/build/src/util.c"));

        // Missing `directory` defaults to the database's parent dir.
        let e2 = &db.entries[2];
        assert_eq!(
            e2.directory,
            PathBuf::from("/proj/build"),
            "relative database path parent"
        );
        // Absolute `file` is returned as written.
        assert_eq!(e2.resolved_file(), PathBuf::from("/abs/path.c"));
        assert_eq!(e2.std.as_deref(), Some("c++17"));
        assert!(e2.arguments.iter().any(|a| a == "-x"));
    }

    #[test]
    fn split_command_handles_quotes_and_escapes() {
        assert_eq!(
            split_command(r#"gcc -DNAME="a b" -I'c d' -o out\ file.o -c x.c"#),
            vec![
                "gcc".to_string(),
                "-DNAME=a b".to_string(),
                "-Ic d".to_string(),
                "-o".to_string(),
                "out file.o".to_string(),
                "-c".to_string(),
                "x.c".to_string(),
            ]
        );
        assert!(split_command("").is_empty());
        assert_eq!(
            split_command("  a   b  "),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(parse_compile_commands_str(Path::new("db.json"), "{not json").is_err());
        // Non-array top level also errors.
        assert!(parse_compile_commands_str(Path::new("db.json"), "{}").is_err());
    }
}
