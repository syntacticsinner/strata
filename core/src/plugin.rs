//! Plugin runtime (roadmap 2.5; decision:
//! `docs/decisions/plugin-runtime.md`).
//!
//! Plugins are separate executables discovered via a `plugin.toml`
//! manifest and invoked as child processes. They speak a versioned
//! JSON protocol on stdin/stdout: the host writes one
//! [`PluginRequest`] and reads one [`PluginResponse`]. `input` and
//! `output` payloads are JSON owned by each command's definition —
//! the runtime does not interpret them, but a manifest may declare
//! per-command [`JsonSchema`]s (`[commands.<name>]`) that the host
//! enforces on the request input and response output.
//!
//! v1 guarantees process isolation (a plugin crash cannot take down
//! the host), a caller-supplied timeout, bounded stderr capture, and
//! protocol-version checking. It is *not* a security sandbox: plugins
//! are trusted local executables and inherit the user's environment.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Optional per-command specifications keyed by command name.
    /// Names must be a subset of `capabilities` when `capabilities` is
    /// non-empty. `input`/`output` schemas are validated by the host
    /// against the request payload and the response `output`.
    #[serde(default)]
    pub commands: BTreeMap<String, CommandSpec>,
    /// Trust level declared by the plugin author (roadmap 2G/G4).
    /// Defaults to `trusted-local`; `sandbox-required` and
    /// `remote-untrusted` plugins are refused at run time because the
    /// host provides no sandbox yet.
    #[serde(default)]
    pub trust: PluginTrust,
}

/// Per-command specification in `plugin.toml` (`[commands.<name>]`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CommandSpec {
    /// Human-readable command description.
    #[serde(default)]
    pub description: Option<String>,
    /// Schema the request `input` must satisfy (validated before the
    /// plugin is spawned).
    #[serde(default)]
    pub input: Option<JsonSchema>,
    /// Schema the response `output` must satisfy (validated before the
    /// output is returned to the caller).
    #[serde(default)]
    pub output: Option<JsonSchema>,
}

/// JSON types usable in a [`JsonSchema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JsonType {
    /// JSON `null`.
    Null,
    /// JSON `true`/`false`.
    Boolean,
    /// JSON integer number.
    Integer,
    /// JSON number (integer or float).
    Number,
    /// JSON string.
    String,
    /// JSON array.
    Array,
    /// JSON object.
    Object,
}

/// A documented subset of JSON Schema for command `input`/`output`
/// payloads: a `type`, optional `required` keys and `properties` for
/// objects, optional `items` for arrays, and optional `enum` values.
/// Additional properties/elements are allowed unless constrained by a
/// nested schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonSchema {
    /// The expected JSON type.
    #[serde(rename = "type")]
    pub kind: JsonType,
    /// Object keys that must be present (ignored for non-objects).
    #[serde(default)]
    pub required: Vec<String>,
    /// Per-key schemas applied to present object properties.
    #[serde(default)]
    pub properties: BTreeMap<String, JsonSchema>,
    /// Element schema applied to every array item.
    #[serde(default)]
    pub items: Option<Box<JsonSchema>>,
    /// Allowed values (any JSON value).
    #[serde(default, rename = "enum")]
    pub enum_values: Vec<serde_json::Value>,
}

impl JsonSchema {
    /// Validate `value` against this schema. `path` is a dotted location
    /// prefix used in error messages (e.g. `input`, `output.items`).
    pub fn validate(&self, value: &serde_json::Value, path: &str) -> Result<(), String> {
        let type_ok = match self.kind {
            JsonType::Null => value.is_null(),
            JsonType::Boolean => value.is_boolean(),
            JsonType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
            JsonType::Number => value.is_number(),
            JsonType::String => value.is_string(),
            JsonType::Array => value.is_array(),
            JsonType::Object => value.is_object(),
        };
        if !type_ok {
            return Err(format!(
                "{path}: expected {}, found {}",
                self.kind.name(),
                json_kind(value)
            ));
        }
        if !self.enum_values.is_empty() && !self.enum_values.contains(value) {
            return Err(format!("{path}: value not in allowed enum"));
        }
        match value {
            serde_json::Value::Object(map) => {
                for key in &self.required {
                    if !map.contains_key(key) {
                        return Err(format!("{path}: missing required key '{key}'"));
                    }
                }
                for (key, subschema) in &self.properties {
                    if let Some(v) = map.get(key) {
                        subschema.validate(v, &format!("{path}.{key}"))?;
                    }
                }
            }
            serde_json::Value::Array(items) => {
                if let Some(subschema) = &self.items {
                    for (i, item) in items.iter().enumerate() {
                        subschema.validate(item, &format!("{path}[{i}]"))?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl JsonType {
    fn name(self) -> &'static str {
        match self {
            JsonType::Null => "null",
            JsonType::Boolean => "boolean",
            JsonType::Integer => "integer",
            JsonType::Number => "number",
            JsonType::String => "string",
            JsonType::Array => "array",
            JsonType::Object => "object",
        }
    }
}

fn json_kind(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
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
    /// Plugin refused by trust policy (roadmap 2G/G4): it declared a
    /// trust level the host cannot satisfy.
    Trust(String),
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
            PluginError::Trust(m) => write!(f, "plugin refused by trust policy: {m}"),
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
    if !m.capabilities.is_empty() {
        for name in m.commands.keys() {
            if !m.capabilities.iter().any(|c| c == name) {
                return Err(PluginError::Manifest(format!(
                    "command '{name}' has a spec but is not in `capabilities`"
                )));
            }
        }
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

/// Trust level governing whether the host may execute a plugin
/// (roadmap 2G/G4; `docs/research/plugin-and-build-sandboxing.md`).
/// Protocol v1 only provides process isolation for `trusted-local`
/// plugins — it is not a security boundary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginTrust {
    /// First-party or user-installed local executables the user already
    /// trusts; run directly as child processes.
    #[default]
    TrustedLocal,
    /// Requires a sandbox (e.g. WASM) the host does not yet provide;
    /// execution is refused until one exists.
    SandboxRequired,
    /// Downloaded or remote code; always refused — remote plugins are
    /// not accepted until sandboxing exists.
    RemoteUntrusted,
}

/// Payload schema versions the host can produce for plugins
/// (`strata plugin run --input` documents). Advertised in every
/// request context so plugins can negotiate (roadmap 2G/G3).
pub const SUPPORTED_PAYLOADS: &[&str] = &[
    "strata-build-model/1",
    "strata-diagnostics/1",
    "strata-entities/1",
    "strata-facts/1",
    "strata-semantic-file/1",
    "strata-result/1",
];

/// Optional host context attached to a [`PluginRequest`] (roadmap
/// 2G/G3). All fields are optional; the whole object is omitted from
/// the wire format when unset so protocol-v1 consumers that ignore
/// unknown fields are unaffected.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PluginContext {
    /// Absolute project root the invocation targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_root: Option<String>,
    /// Selected entity or query the plugin should focus on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    /// Build variant/configuration the invocation targets (the
    /// serialized `core::variant::Variant`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<serde_json::Value>,
    /// Named analysis profile requested by the caller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_profile: Option<String>,
    /// Payload schema versions the host can produce/consume.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub supported_payloads: Vec<String>,
    /// Trust level the host assigned this plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust_level: Option<PluginTrust>,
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
    /// Optional host context (roadmap 2G/G3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<PluginContext>,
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

/// Build a request for `command` with no host context.
pub fn request<'a>(command: &'a str, input: &'a serde_json::Value) -> PluginRequest<'a> {
    PluginRequest {
        protocol: PROTOCOL_VERSION,
        command,
        input,
        context: None,
    }
}

/// Build a request for `command` carrying `context` (roadmap 2G/G3).
pub fn request_with_context<'a>(
    command: &'a str,
    input: &'a serde_json::Value,
    context: PluginContext,
) -> PluginRequest<'a> {
    PluginRequest {
        protocol: PROTOCOL_VERSION,
        command,
        input,
        context: Some(context),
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
    // Trust policy (roadmap 2G/G4): only trusted-local plugins run.
    // sandbox-required needs a sandbox the host lacks; remote-untrusted
    // is never accepted until sandboxing exists.
    match manifest.trust {
        PluginTrust::TrustedLocal => {}
        PluginTrust::SandboxRequired => {
            return Err(PluginError::Trust(format!(
                "plugin '{}' requires a sandbox the host does not provide",
                manifest.name
            )));
        }
        PluginTrust::RemoteUntrusted => {
            return Err(PluginError::Trust(format!(
                "plugin '{}' is remote-untrusted; remote plugins are not accepted",
                manifest.name
            )));
        }
    }
    let spec = manifest.commands.get(req.command);
    if let Some(schema) = spec.and_then(|s| s.input.as_ref()) {
        schema
            .validate(req.input, "input")
            .map_err(|e| PluginError::Protocol(format!("input violates command schema: {e}")))?;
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
    let output = response.output.unwrap_or(serde_json::Value::Null);
    if let Some(schema) = spec.and_then(|s| s.output.as_ref()) {
        schema
            .validate(&output, "output")
            .map_err(|e| PluginError::Protocol(format!("output violates command schema: {e}")))?;
    }
    Ok(output)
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
            commands: BTreeMap::new(),
            trust: PluginTrust::TrustedLocal,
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
    fn manifest_parses_trust_level() {
        let dir = temp_dir("manifest_parses_trust_level");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(
            &path,
            "name = \"p\"\nversion = \"1\"\ncommand = [\"true\"]\ntrust = \"sandbox-required\"\n",
        )
        .unwrap();
        let m = parse_manifest(&path).unwrap();
        assert_eq!(m.trust, PluginTrust::SandboxRequired);
    }

    #[test]
    fn run_plugin_refuses_sandbox_required() {
        let dir = temp_dir("run_plugin_refuses_sandbox_required");
        let mut m = manifest(&["true"]);
        m.trust = PluginTrust::SandboxRequired;
        let input = serde_json::json!({});
        let req = request("ping", &input);
        assert!(matches!(
            run_plugin(&m, &dir, &req, Duration::from_secs(1)),
            Err(PluginError::Trust(_))
        ));
    }

    #[test]
    fn run_plugin_refuses_remote_untrusted() {
        let dir = temp_dir("run_plugin_refuses_remote_untrusted");
        let mut m = manifest(&["true"]);
        m.trust = PluginTrust::RemoteUntrusted;
        let input = serde_json::json!({});
        let req = request("ping", &input);
        assert!(matches!(
            run_plugin(&m, &dir, &req, Duration::from_secs(1)),
            Err(PluginError::Trust(_))
        ));
    }

    #[test]
    fn request_serializes_context() {
        let input = serde_json::json!({});
        let ctx = PluginContext {
            project_root: Some("/repo".to_string()),
            entity: Some("file:a.rs#f".to_string()),
            variant: Some(serde_json::json!({"platform": "linux"})),
            analysis_profile: Some("default".to_string()),
            supported_payloads: SUPPORTED_PAYLOADS.iter().map(|s| s.to_string()).collect(),
            trust_level: Some(PluginTrust::TrustedLocal),
        };
        let req = request_with_context("ping", &input, ctx);
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v["protocol"], serde_json::json!(PROTOCOL_VERSION));
        assert_eq!(v["context"]["project_root"], "/repo");
        assert_eq!(v["context"]["trust_level"], "trusted-local");
        assert!(v["context"]["supported_payloads"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("strata-entities/1")));
        // No context -> the field is omitted entirely.
        let bare = serde_json::to_value(request("ping", &input)).unwrap();
        assert!(bare.get("context").is_none());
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

    #[test]
    fn parses_command_specs() {
        let dir = temp_dir("parses_command_specs");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(
            &path,
            r#"name = "p"
version = "1"
command = ["true"]
capabilities = ["ping", "echo"]

[commands.ping]
description = "liveness"
input = { type = "object", required = ["token"] }
output = { type = "object", required = ["pong"], properties = { pong = { type = "boolean" } } }

[commands.echo]
input = { type = "string" }
"#,
        )
        .unwrap();
        let m = parse_manifest(&path).unwrap();
        let ping = &m.commands["ping"];
        assert_eq!(ping.description.as_deref(), Some("liveness"));
        let input = ping.input.as_ref().unwrap();
        assert_eq!(input.kind, JsonType::Object);
        assert_eq!(input.required, vec!["token"]);
        let pong = &ping.output.as_ref().unwrap().properties["pong"];
        assert_eq!(pong.kind, JsonType::Boolean);
        assert_eq!(
            m.commands["echo"].input.as_ref().unwrap().kind,
            JsonType::String
        );
    }

    #[test]
    fn rejects_spec_for_undeclared_capability() {
        let dir = temp_dir("rejects_spec_for_undeclared_capability");
        let path = dir.join(MANIFEST_FILE);
        std::fs::write(
            &path,
            "name = \"p\"\nversion = \"1\"\ncommand = [\"true\"]\ncapabilities = [\"ping\"]\n\n[commands.bogus]\n",
        )
        .unwrap();
        assert!(matches!(
            parse_manifest(&path),
            Err(PluginError::Manifest(_))
        ));
    }

    #[test]
    fn schema_validate_covers_types_required_and_items() {
        let schema: JsonSchema = toml::from_str(
            r#"type = "object"
required = ["name", "tags"]
properties = { name = { type = "string" }, tags = { type = "array", items = { type = "integer" } } }
"#,
        )
        .unwrap();
        assert!(schema
            .validate(&serde_json::json!({"name": "x", "tags": [1, 2]}), "input")
            .is_ok());
        assert!(schema
            .validate(&serde_json::json!({"name": "x"}), "input")
            .is_err());
        assert!(schema
            .validate(&serde_json::json!({"name": "x", "tags": ["a"]}), "input")
            .is_err());
        assert!(schema
            .validate(&serde_json::json!({"name": 1, "tags": []}), "input")
            .is_err());

        let int: JsonSchema = toml::from_str("type = \"integer\"").unwrap();
        assert!(int.validate(&serde_json::json!(3), "v").is_ok());
        assert!(int.validate(&serde_json::json!(3.5), "v").is_err());
        assert!(int.validate(&serde_json::json!("3"), "v").is_err());

        let en: JsonSchema = toml::from_str("type = \"string\"\nenum = [\"a\", \"b\"]").unwrap();
        assert!(en.validate(&serde_json::json!("a"), "v").is_ok());
        assert!(en.validate(&serde_json::json!("c"), "v").is_err());
    }

    #[test]
    fn run_plugin_enforces_input_and_output_schemas() {
        let dir = temp_dir("run_plugin_enforces_schemas");
        // Plugin echoes a fixed output regardless of input.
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
        let mut m = manifest(&["sh", "pong.sh"]);
        m.commands.insert(
            "ping".to_string(),
            CommandSpec {
                description: None,
                input: Some(
                    toml::from_str::<JsonSchema>("type = \"object\"\nrequired = [\"token\"]")
                        .unwrap(),
                ),
                output: Some(
                    toml::from_str::<JsonSchema>("type = \"object\"\nrequired = [\"missing\"]")
                        .unwrap(),
                ),
            },
        );

        // Missing required input key → rejected before spawn.
        let bad_input = serde_json::json!({});
        let req = request("ping", &bad_input);
        assert!(matches!(
            run_plugin(&m, &dir, &req, Duration::from_secs(5)),
            Err(PluginError::Protocol(_))
        ));

        // Valid input, but plugin output violates the output schema.
        let good_input = serde_json::json!({"token": "t"});
        let req = request("ping", &good_input);
        match run_plugin(&m, &dir, &req, Duration::from_secs(5)) {
            Err(PluginError::Protocol(e)) => assert!(e.contains("output violates")),
            other => panic!("expected schema Protocol error, got {other:?}"),
        }

        // Drop the output schema → the same run succeeds.
        m.commands.get_mut("ping").unwrap().output = None;
        let req = request("ping", &good_input);
        let out = run_plugin(&m, &dir, &req, Duration::from_secs(5)).unwrap();
        assert_eq!(out["pong"], serde_json::json!(true));
    }
}
