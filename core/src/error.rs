//! `strata-error/1` structured error objects (roadmap 2G/G1;
//! `docs/decisions/structured-query-results.md` §3).
//!
//! Commands invoked with `--json` report failures as a versioned JSON
//! object on stderr instead of ad-hoc text, so machine consumers get a
//! stable `{schema, code, message, context}` shape. `code` is a stable
//! snake-case identifier; `class` maps to the documented exit-code
//! classes (usage / not-found / analysis-failed / internal) so callers
//! can distinguish user error from tool failure without parsing text.

use serde::Serialize;

/// Schema name for structured CLI error objects.
pub const ERROR_SCHEMA: &str = "strata-error/1";

/// Exit-code class for a [`ErrorEnvelope`], per the structured-results
/// decision: usage errors (bad flags/arguments), not-found resources,
/// analysis failures, and internal errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorClass {
    /// Bad flags, arguments, or request shape (exit 2 semantics).
    Usage,
    /// A referenced file, directory, database, or entity does not
    /// exist or cannot be read.
    NotFound,
    /// An analysis/parse/classification engine failed on its input.
    AnalysisFailed,
    /// Store, serialization, or other internal failure.
    Internal,
}

/// A structured `strata-error/1` object emitted on stderr by `--json`
/// commands.
#[derive(Debug, Clone, Serialize)]
pub struct ErrorEnvelope {
    /// Always [`ERROR_SCHEMA`].
    pub schema: &'static str,
    /// Stable snake-case error code (e.g. `not_found`, `parse_failed`).
    pub code: String,
    /// Exit-code class.
    pub class: ErrorClass,
    /// Human-readable message.
    pub message: String,
    /// Optional structured context (paths, queries, offending values).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<serde_json::Value>,
}

impl ErrorEnvelope {
    /// Build an envelope with no context.
    pub fn new(code: &str, class: ErrorClass, message: impl Into<String>) -> Self {
        Self {
            schema: ERROR_SCHEMA,
            code: code.to_string(),
            class,
            message: message.into(),
            context: None,
        }
    }

    /// Attach structured context.
    pub fn with_context(mut self, context: serde_json::Value) -> Self {
        self.context = Some(context);
        self
    }

    /// Serialize to a single-line JSON string.
    pub fn to_json_string(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            format!(
                "{{\"schema\":\"{ERROR_SCHEMA}\",\"code\":\"internal\",\"class\":\"internal\",\"message\":\"error serialization failed\"}}"
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_serializes_schema_fields() {
        let e = ErrorEnvelope::new("not_found", ErrorClass::NotFound, "missing db")
            .with_context(serde_json::json!({"path": "/x.db"}));
        let v: serde_json::Value = serde_json::from_str(&e.to_json_string()).unwrap();
        assert_eq!(v["schema"], "strata-error/1");
        assert_eq!(v["code"], "not_found");
        assert_eq!(v["class"], "not-found");
        assert_eq!(v["message"], "missing db");
        assert_eq!(v["context"]["path"], "/x.db");
    }

    #[test]
    fn envelope_omits_empty_context() {
        let e = ErrorEnvelope::new("usage", ErrorClass::Usage, "bad flag");
        let v: serde_json::Value = serde_json::from_str(&e.to_json_string()).unwrap();
        assert!(v.get("context").is_none());
    }
}
