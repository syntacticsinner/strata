//! Plugin runtime (roadmap 2.5; decision:
//! `docs/decisions/plugin-runtime.md`).
//!
//! Plugins are separate executables discovered via a `plugin.toml`
//! manifest and invoked as child processes. They speak a versioned
//! JSON protocol on stdin/stdout: the host writes one
//! [`PluginRequest`] and reads one [`PluginResponse`]. `input` and
//! `output` payloads are opaque JSON owned by each command's
//! definition — the runtime does not interpret them.
//!
//! v1 guarantees process isolation (a plugin crash cannot take down
//! the host), a caller-supplied timeout, bounded stderr capture, and
//! protocol-version checking. It is *not* a security sandbox: plugins
//! are trusted local executables and inherit the user's environment.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Protocol version implemented by this host.
pub const PROTOCOL_VERSION: u32 = 1;
/// Manifest file name inside a plugin directory.
pub const MANIFEST_FILE: &str = "plugin.toml";
/// Default per-invocation timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
/// Maximum response bytes read from a plugin's stdout.
const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
/// Maximum stderr bytes retained for error reporting.
const MAX_STDERR_BYTES: u64 = 64 * 1024;
/// Poll interval while waiting for a plugin to exit.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// A parsed `plugin.toml` manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Unique plugin name.
    pub name: String,
    /// Plugin version string.
    pub version: String,
    /// Protocol version the plugin speaks; must equal
    /// [`PROTOCOL_VERSION`].
    #[serde(default = "default_protocol")]
    pub protocol: u32,
    /// argv used to launch the plugin. Relative paths resolve against
    /// the plugin directory (the process runs with it as cwd).
    pub command: Vec<String>,
    /// Optional human-readable description.
    #[serde(default)]
    pub description: Option<String>,
    /// Commands the plugin claims to support. When non-empty, the host
    /// rejects commands not listed here.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

fn default_protocol() -> u32 {
    PROTOCOL_VERSION
}

/// Errors from manifest loading, protocol handling, and plugin
/// execution.
#[derive(Debug)]
pub enum PluginError {
    /// Filesystem or process error.
    Io(std::io::Error),
    /// Manifest file missing, unparsable, or invalid.
    Manifest(String),
    /// Protocol violation (version mismatch, malformed response).
    Protocol(String),
    /// Plugin exceeded the invocation timeout and was killed.
    Timeout,
    /// Plugin exited non-zero or produced no valid response.
    Failed { code: Option<i32>, stderr: String },
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginError::Io(e) => write!(f, "{e}"),
            PluginError::Manifest(m) => write!(f, "invalid plugin manifest: {m}"),
            PluginError::Protocol(m) => write!(f, "plugin protocol error: {m}"),
            PluginError::Timeout => write!(f, "plugin timed out"),
            PluginError::Failed { code, stderr } => match code {
                Some(c) => write!(f, "plugin exited with code {c}: {stderr}"),
                None => write!(f, "plugin failed: {stderr}"),
            },
        }
    }
}

impl std::error::Error for PluginError {}

impl From<std::io::Error> for PluginError {
    fn from(e: std::io::Error) -> Self {
        PluginError::Io(e)
    }
}

/// Parse and validate a `plugin.toml` manifest.
pub fn parse_manifest(path: &Path) -> Result<PluginManifest, PluginError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| PluginError::Manifest(format!("{}: {e}", path.display())))?;
    let manifest: PluginManifest = toml::from_str(&text)
        .map_err(|e| PluginError::Manifest(format!("{}: {e}", path.display())))?;
    validate_manifest(&manifest)?;
    Ok(manifest)
}

fn validate_manifest(m: &PluginManifest) -> Result<(), PluginError> {
    if m.name.trim().is_empty() {
        return Err(PluginError::Manifest("missing `name`".to_string()));
    }
    if m.command.is_empty() || m.command.iter().any(|a| a.is_empty()) {
        return Err(PluginError::Manifest(
            "`command` must be a non-empty argv".to_string(),
        ));
    }
    if m.protocol != PROTOCOL_VERSION {
        return Err(PluginError::Manifest(format!(
            "unsupported protocol {} (host speaks {PROTOCOL_VERSION})",
            m.protocol
        )));
    }
    Ok(())
}

/// A plugin directory entry discovered under a plugins root.
#[derive(Debug)]
pub struct PluginEntry {
    /// Plugin directory (contains `plugin.toml`).
    pub dir: PathBuf,
    /// Parsed manifest, or the parse/validation error.
    pub manifest: Result<PluginManifest, String>,
}

/// Discover plugins: immediate subdirectories of `dir` containing a
/// `plugin.toml`. `dir` itself is not treated as a plugin. Entries
/// with invalid manifests are returned with their error so callers
/// can report them.
pub fn discover_plugins(dir: &Path) -> std::io::Result<Vec<PluginEntry>> {
    let mut entries = Vec::new();
    let read = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
        Err(e) => return Err(e),
    };
    for entry in read.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let manifest_path = path.join(MANIFEST_FILE);
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = parse_manifest(&manifest_path).map_err(|e| e.to_string());
        entries.push(PluginEntry {
            dir: path,
            manifest,
        });
    }
    entries.sort_by(|a, b| a.dir.cmp(&b.dir));
    Ok(entries)
}

/// A protocol-v1 request sent to a plugin.
#[derive(Serialize)]
pub struct PluginRequest<'a> {
    /// Always [`PROTOCOL_VERSION`].
    pub protocol: u32,
    /// Command/capability name.
    pub command: &'a str,
    /// Opaque JSON input owned by the command.
    pub input: &'a serde_json::Value,
}

/// A protocol-v1 response received from a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginResponse {
    /// Must equal [`PROTOCOL_VERSION`].
    pub protocol: u32,
    /// Whether the command succeeded.
    pub ok: bool,
    /// Command output when `ok`.
    #[serde(default)]
    pub output: Option<serde_json::Value>,
    /// Failure description when not `ok`.
    #[serde(default)]
    pub error: Option<String>,
}

/// Build a request for `command`.
pub fn request<'a>(command: &'a str, input: &'a serde_json::Value) -> PluginRequest<'a> {
    PluginRequest {
        protocol: PROTOCOL_VERSION,
        command,
        input,
    }
}

/// Run a plugin to completion: spawn `manifest.command` with cwd set to
/// `plugin_dir`, write `req` as one JSON object to stdin, and read one
/// JSON response from stdout. Kills the child after `timeout`.
///
/// `plugin_dir` is only used for the working directory; the manifest's
/// `command` is launched verbatim (PATH lookup applies to bare names).
pub fn run_plugin(
    manifest: &PluginManifest,
    plugin_dir: &Path,
    req: &PluginRequest<'_>,
    timeout: Duration,
) -> Result<serde_json::Value, PluginError> {
    if !manifest.capabilities.is_empty() && !manifest.capabilities.iter().any(|c| c == req.command)
    {
        return Err(PluginError::Protocol(format!(
            "command '{}' not in manifest capabilities",
            req.command
        )));
    }

    let mut child = Command::new(&manifest.command[0])
        .args(&manifest.command[1..])
        .current_dir(plugin_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let request_json = serde_json::to_string(req)
        .map_err(|e| PluginError::Protocol(format!("failed to encode request: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        // A plugin that exits early may close the pipe; ignore EPIPE.
        let _ = stdin.write_all(request_json.as_bytes());
        let _ = stdin.write_all(b"\n");
    }

    // Drain stdout/stderr on threads so a chatty plugin cannot deadlock
    // on a full pipe buffer.
    let stdout = child.stdout.take().expect("stdout piped");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(MAX_RESPONSE_BYTES + 1).read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let stderr = child.stderr.take().expect("stderr piped");
    let (stderr_tx, stderr_rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr.take(MAX_STDERR_BYTES + 1).read_to_end(&mut buf);
        let _ = stderr_tx.send(buf);
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait()? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PluginError::Timeout);
            }
            None => thread::sleep(POLL_INTERVAL),
        }
    };

    let stdout_bytes = rx
        .recv()
        .map_err(|_| PluginError::Protocol("plugin stdout reader failed".to_string()))?;
    let stderr_bytes = stderr_rx.recv().unwrap_or_default();
    let stderr_text = String::from_utf8_lossy(&stderr_bytes).trim().to_string();

    if !status.success() {
        return Err(PluginError::Failed {
            code: status.code(),
            stderr: stderr_text,
        });
    }
    if stdout_bytes.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(PluginError::Protocol(format!(
            "response exceeds {MAX_RESPONSE_BYTES} bytes"
        )));
    }

    let text = String::from_utf8_lossy(&stdout_bytes);
    let response: PluginResponse = serde_json::from_str(text.trim())
        .map_err(|e| PluginError::Protocol(format!("malformed response ({}): {e}", stderr_text)))?;
    if response.protocol != PROTOCOL_VERSION {
        return Err(PluginError::Protocol(format!(
            "unsupported response protocol {}",
            response.protocol
        )));
    }
    if !response.ok {
        return Err(PluginError::Failed {
            code: None,
            stderr: response
                .error
                .unwrap_or_else(|| "plugin reported failure".to_string()),
        });
    }
    Ok(response.output.unwrap_or(serde_json::Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("strata-plugin-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn manifest(command: &[&str]) -> PluginManifest {
        PluginManifest {
            name: "test".to_string(),
            version: "0.1.0".to_string(),
            protocol: PROTOCOL_VERSION,
            command: command.iter().map(|s| s.to_string()).collect(),
            description: None,
            capabilities: vec!["ping".to_string()],
        }
    }

    #[test]
    fn parses_valid_manifest() {
        let dir = temp_dir("parses_valid_manifest");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(
            &path,
            "name = \"p\"\nversion = \"1\"\ncommand = [\"sh\", \"-c\", \"true\"]\ncapabilities = [\"ping\"]\n",
        )
        .unwrap();
        let m = parse_manifest(&path).unwrap();
        assert_eq!(m.name, "p");
        assert_eq!(m.protocol, PROTOCOL_VERSION);
        assert_eq!(m.capabilities, vec!["ping"]);
    }

    #[test]
    fn rejects_wrong_protocol() {
        let dir = temp_dir("rejects_wrong_protocol");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(
            &path,
            "name = \"p\"\nversion = \"1\"\nprotocol = 99\ncommand = [\"true\"]\n",
        )
        .unwrap();
        assert!(matches!(
            parse_manifest(&path),
            Err(PluginError::Manifest(_))
        ));
    }

    #[test]
    fn rejects_empty_command() {
        let dir = temp_dir("rejects_empty_command");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(&path, "name = \"p\"\nversion = \"1\"\ncommand = []\n").unwrap();
        assert!(matches!(
            parse_manifest(&path),
            Err(PluginError::Manifest(_))
        ));
    }

    /// A shell plugin that consumes stdin and replies with a fixed
    /// protocol response.
    #[test]
    fn run_plugin_round_trip() {
        let dir = temp_dir("run_plugin_round_trip");
        let script = dir.join("pong.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' '{\"protocol\":1,\"ok\":true,\"output\":{\"pong\":true}}'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let m = manifest(&["sh", "pong.sh"]);
        let input = serde_json::json!({});
        let req = request("ping", &input);
        let out = run_plugin(&m, &dir, &req, Duration::from_secs(5)).unwrap();
        assert_eq!(out["pong"], serde_json::json!(true));
    }

    #[test]
    fn run_plugin_rejects_undeclared_command() {
        let dir = temp_dir("run_plugin_rejects_undeclared_command");
        let m = manifest(&["true"]);
        let input = serde_json::json!({});
        let req = request("explode", &input);
        assert!(matches!(
            run_plugin(&m, &dir, &req, Duration::from_secs(1)),
            Err(PluginError::Protocol(_))
        ));
    }

    #[test]
    fn run_plugin_times_out() {
        let dir = temp_dir("run_plugin_times_out");
        let m = manifest(&["sleep", "30"]);
        let input = serde_json::json!({});
        let req = request("ping", &input);
        assert!(matches!(
            run_plugin(&m, &dir, &req, Duration::from_millis(100)),
            Err(PluginError::Timeout)
        ));
    }

    #[test]
    fn run_plugin_reports_plugin_error() {
        let dir = temp_dir("run_plugin_reports_plugin_error");
        let m = manifest(&["sh", "-c", "exit 3"]);
        let input = serde_json::json!({});
        let req = request("ping", &input);
        match run_plugin(&m, &dir, &req, Duration::from_secs(5)) {
            Err(PluginError::Failed { code, .. }) => assert_eq!(code, Some(3)),
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn discover_finds_manifest_dirs() {
        let root = temp_dir("discover");
        let pdir = root.join("plug");
        std::fs::create_dir(&pdir).unwrap();
        std::fs::write(
            pdir.join(MANIFEST_FILE),
            "name = \"plug\"\nversion = \"1\"\ncommand = [\"true\"]\n",
        )
        .unwrap();
        // A subdirectory without a manifest is skipped.
        std::fs::create_dir(root.join("not-a-plugin")).unwrap();
        let entries = discover_plugins(&root).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].dir, pdir);
        assert!(entries[0].manifest.is_ok());
    }
}
