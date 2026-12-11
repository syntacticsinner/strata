//! `strata-result/1` structured result envelope.
//!
//! Every `--json` command output is wrapped in this versioned envelope per
//! [`docs/decisions/structured-query-results.md`](../../../docs/decisions/structured-query-results.md)
//! so CLI, plugins, LSP, and UI consumers share one contract carrying schema
//! name, normalized request parameters, snapshot identity, status,
//! limitations, and pagination metadata.
//!
//! `results` holds the command's structured payload verbatim — arrays of
//! typed items for collection commands, summary objects for single-result
//! commands. Per-command payload shapes are the same shapes `--json`
//! emitted before the envelope existed; they are versioned separately under
//! the plugin payload catalog (`core::plugin::SUPPORTED_PAYLOADS`).

use serde::Serialize;
use serde_json::Value;

use crate::variant::Variant;

/// Schema name for the result envelope.
pub const RESULT_SCHEMA: &str = "strata-result/1";

/// Execution status of a structured result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ResultStatus {
    /// The command completed with full coverage of its inputs.
    Ok,
    /// The command produced results but some inputs failed or were skipped.
    Partial,
    /// The command failed; `results` may be empty or absent payload.
    Failed,
}

/// Snapshot identity for the data a result was computed from.
#[derive(Debug, Clone, Default, Serialize)]
pub struct SnapshotInfo {
    /// Repository root or primary input path the command ran against.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    /// VCS revision, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Project-config fingerprint (`strata.toml`), when a config applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_fingerprint: Option<String>,
    /// Canonical variant string facts were tagged/filtered with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl SnapshotInfo {
    /// Snapshot for a command scoped to `path`, tagged with `variant`.
    /// Populates `revision` from the enclosing git worktree when one
    /// exists (best-effort `.git` metadata read, no subprocess).
    pub fn for_path(path: &str, variant: Option<&Variant>) -> Self {
        SnapshotInfo {
            root: Some(path.to_string()),
            revision: crate::vcs::head_revision(std::path::Path::new(path)),
            config_fingerprint: None,
            variant: variant
                .filter(|v| !v.is_agnostic())
                .map(|v| v.to_canonical_string()),
        }
    }

    /// Snapshot for a command scoped to `path` that discovered `config`
    /// (`strata.toml`); attaches its fingerprint when present.
    pub fn for_path_with_config(
        path: &str,
        variant: Option<&Variant>,
        config: Option<&crate::config::ProjectConfig>,
    ) -> Self {
        let mut s = Self::for_path(path, variant);
        if let Some(c) = config {
            s.config_fingerprint = Some(format!("{:016x}", c.fingerprint()));
        }
        s
    }

    /// Attach the fingerprint of the `strata.toml` that applied to the
    /// command (`ProjectConfig::fingerprint`, hex-encoded).
    pub fn with_config_fingerprint(mut self, fingerprint: u64) -> Self {
        self.config_fingerprint = Some(format!("{fingerprint:016x}"));
        self
    }
}

/// Pagination metadata for potentially truncated result sets.
#[derive(Debug, Clone, Serialize)]
pub struct PageInfo {
    /// Maximum items the command was asked to return, when bounded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Number of items actually returned.
    pub returned: usize,
    /// Whether more items may exist beyond `returned`.
    pub truncated: bool,
    /// Opaque cursor for fetching the next page — keyset fact id on
    /// `strata facts`/`callers`/`callees`, result offset on
    /// `strata search`/`reach`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl PageInfo {
    /// Page metadata for a bounded query that returned `returned` items.
    ///
    /// `truncated` is set when the result count reached the requested limit —
    /// a conservative "possibly more" signal until keyset cursors exist.
    pub fn bounded(limit: Option<usize>, returned: usize) -> Self {
        PageInfo {
            limit,
            returned,
            truncated: limit.is_some_and(|l| returned >= l),
            cursor: None,
        }
    }
}

/// The `strata-result/1` envelope wrapping one command's structured output.
#[derive(Debug, Clone, Serialize)]
pub struct ResultEnvelope {
    /// Always [`RESULT_SCHEMA`].
    pub schema: &'static str,
    /// CLI command name (e.g. `"dataflow"`, `"facts"`).
    pub command: String,
    /// Normalized request parameters for this invocation.
    pub request: Value,
    /// Snapshot identity, when the command is path/store-scoped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotInfo>,
    /// Execution status.
    pub status: ResultStatus,
    /// The command's structured result payload.
    pub results: Value,
    /// Derivation/provenance links for the results (entity keys, fact ids).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Value>,
    /// Known gaps and assumptions for this run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limitations: Vec<String>,
    /// Optional analyzed/unknown counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Value>,
    /// Pagination metadata for bounded result sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PageInfo>,
}

impl ResultEnvelope {
    /// An `ok`-status envelope for `command` with the given request and payload.
    pub fn new(command: &str, request: Value, results: Value) -> Self {
        ResultEnvelope {
            schema: RESULT_SCHEMA,
            command: command.to_string(),
            request,
            snapshot: None,
            status: ResultStatus::Ok,
            results,
            evidence: Vec::new(),
            limitations: Vec::new(),
            coverage: None,
            page: None,
        }
    }

    /// Attach snapshot identity.
    pub fn snapshot(mut self, snapshot: SnapshotInfo) -> Self {
        self.snapshot = Some(snapshot);
        self
    }

    /// Override the execution status.
    pub fn status(mut self, status: ResultStatus) -> Self {
        self.status = status;
        self
    }

    /// Attach known-gap/assumption strings.
    pub fn limitations<I, S>(mut self, limitations: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.limitations = limitations.into_iter().map(Into::into).collect();
        self
    }

    /// Attach coverage counts.
    pub fn coverage(mut self, coverage: Value) -> Self {
        self.coverage = Some(coverage);
        self
    }

    /// Attach pagination metadata.
    pub fn page(mut self, page: PageInfo) -> Self {
        self.page = Some(page);
        self
    }

    /// Serialize the envelope as pretty JSON for stdout.
    pub fn to_json_string_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_serializes_required_fields() {
        let env = ResultEnvelope::new("facts", json!({"db": "f.db"}), json!({"count": 0}));
        let v = serde_json::to_value(&env).unwrap();
        assert_eq!(v["schema"], "strata-result/1");
        assert_eq!(v["command"], "facts");
        assert_eq!(v["status"], "ok");
        assert_eq!(v["results"]["count"], 0);
        assert!(v.get("snapshot").is_none());
        assert!(v.get("page").is_none());
        assert!(v.get("limitations").is_none());
    }

    #[test]
    fn envelope_serializes_optional_fields() {
        let env = ResultEnvelope::new("reach", json!({}), json!([]))
            .snapshot(SnapshotInfo::for_path("db.sqlite", None))
            .status(ResultStatus::Partial)
            .limitations(["approximation note"])
            .page(PageInfo::bounded(Some(10), 10));
        let v = serde_json::to_value(&env).unwrap();
        assert_eq!(v["status"], "partial");
        assert_eq!(v["snapshot"]["root"], "db.sqlite");
        assert_eq!(v["limitations"][0], "approximation note");
        assert_eq!(v["page"]["truncated"], true);
        assert_eq!(v["page"]["returned"], 10);
    }

    #[test]
    fn page_truncated_only_at_limit() {
        assert!(!PageInfo::bounded(Some(10), 3).truncated);
        assert!(PageInfo::bounded(Some(10), 10).truncated);
        assert!(!PageInfo::bounded(None, 100).truncated);
    }
}
