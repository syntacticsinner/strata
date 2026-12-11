//! `strata export` / `strata import`: portable JSON serialization of a
//! fact store (roadmap 2.6).
//!
//! Facts are exported as a JSON array preserving each row's payload
//! verbatim, so a store can be moved between machines or archived without
//! depending on this build's fact-type knowledge.

use strata_core::fact_store::{Certainty, ExportedFact, FactStore, Provenance, SourceKind};

/// Serialize every fact in `store` as a pretty-printed JSON array.
pub fn export_json(store: &FactStore) -> Result<String, String> {
    let facts = store.export_facts().map_err(|e| e.to_string())?;
    let values: Vec<serde_json::Value> = facts.iter().map(exported_to_json).collect();
    serde_json::to_string_pretty(&serde_json::Value::Array(values)).map_err(|e| e.to_string())
}

pub fn exported_to_json(fact: &ExportedFact) -> serde_json::Value {
    // Embed the payload as structured JSON when possible; fall back to the
    // raw string so export never fails on unexpected data.
    let data = serde_json::from_str::<serde_json::Value>(&fact.data)
        .unwrap_or_else(|_| serde_json::Value::String(fact.data.clone()));
    serde_json::json!({
        "fact_type": fact.fact_type,
        "data": data,
        "source": fact.provenance.source,
        "producer": fact.provenance.producer,
        "configuration": fact.provenance.configuration,
        "assumptions": fact.provenance.assumptions,
        "source_kind": fact.provenance.source_kind.as_ref().map(|k| k.as_str()),
        "revision": fact.provenance.revision,
        "certainty": fact.provenance.certainty.as_str(),
        "producer_version": fact.provenance.producer_version,
        "derived_from": fact.provenance.derived_from,
        "variant": fact.variant,
        "schema_version": fact.schema_version,
    })
}

/// Parse exported JSON and insert every fact into `store`. Returns the
/// number of facts inserted.
pub fn import_json(store: &FactStore, text: &str) -> Result<usize, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("invalid JSON: {e}"))?;
    let arr = value
        .as_array()
        .ok_or_else(|| "expected a JSON array of facts".to_string())?;
    let mut facts = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        facts.push(json_to_exported(v).map_err(|e| format!("fact {i}: {e}"))?);
    }
    store.import_facts(&facts).map_err(|e| e.to_string())
}

/// Import plugin-produced facts (`strata-facts/1` export rows) into
/// `store`, re-tagging provenance per the plugin-fact contract
/// (`plugin-payload-catalog.md` §3): producer becomes
/// `plugin:<name>`, `producer_version` records the manifest version,
/// `source_kind` is `Plugin`, certainty is reset to `Possible` at the
/// trust boundary, and a `trust:<level>` assumption records the trust
/// level at production time.
pub fn import_plugin_facts(
    store: &FactStore,
    plugin_name: &str,
    plugin_version: &str,
    trust_level: &str,
    output: &serde_json::Value,
) -> Result<usize, String> {
    let arr = output
        .as_array()
        .ok_or_else(|| "plugin output is not a JSON array of facts (strata-facts/1)".to_string())?;
    let mut facts = Vec::with_capacity(arr.len());
    for (i, v) in arr.iter().enumerate() {
        let mut fact = json_to_exported(v).map_err(|e| format!("fact {i}: {e}"))?;
        fact.provenance.producer = format!("plugin:{plugin_name}");
        fact.provenance.producer_version = Some(plugin_version.to_string());
        fact.provenance.source_kind = Some(SourceKind::Plugin);
        fact.provenance.certainty = Certainty::Possible;
        let trust_tag = format!("trust:{trust_level}");
        if !fact.provenance.assumptions.contains(&trust_tag) {
            fact.provenance.assumptions.push(trust_tag);
        }
        facts.push(fact);
    }
    store.import_facts(&facts).map_err(|e| e.to_string())
}

fn json_to_exported(value: &serde_json::Value) -> Result<ExportedFact, String> {
    let str_field = |key: &str| -> Result<String, String> {
        value[key]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("missing or invalid '{key}'"))
    };
    let fact_type = str_field("fact_type")?;
    // `data` was embedded as parsed JSON on export; re-serialize verbatim.
    let data = match &value["data"] {
        serde_json::Value::Null => "null".to_string(),
        other => serde_json::to_string(other).map_err(|e| e.to_string())?,
    };
    let configuration = match &value["configuration"] {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        _ => return Err("invalid 'configuration'".to_string()),
    };
    let assumptions = value["assumptions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    // `variant` is absent in exports predating the variant column.
    let variant = match &value["variant"] {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) => Some(s.clone()),
        _ => return Err("invalid 'variant'".to_string()),
    };
    // `schema_version` is absent in exports predating fact schema
    // versioning; `None` lets the store apply the current version.
    let schema_version = match &value["schema_version"] {
        serde_json::Value::Null => None,
        serde_json::Value::Number(n) => n.as_u64().map(|v| v as u32),
        _ => return Err("invalid 'schema_version'".to_string()),
    };
    // Evidence-envelope fields (integration-contracts §2) are absent in
    // older exports; missing values become the unspecified defaults.
    let opt_str = |key: &str| -> Result<Option<String>, String> {
        match &value[key] {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) => Ok(Some(s.clone())),
            _ => Err(format!("invalid '{key}'")),
        }
    };
    let source_kind = opt_str("source_kind")?.map(|s| SourceKind::parse(&s));
    let certainty = match &value["certainty"] {
        serde_json::Value::Null => Certainty::default(),
        serde_json::Value::String(s) => Certainty::parse(s),
        _ => return Err("invalid 'certainty'".to_string()),
    };
    let derived_from = value["derived_from"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(ExportedFact {
        fact_type,
        data,
        variant,
        schema_version,
        provenance: Provenance {
            source: str_field("source")?,
            producer: str_field("producer")?,
            configuration,
            assumptions,
            source_kind,
            revision: opt_str("revision")?,
            certainty,
            producer_version: opt_str("producer_version")?,
            derived_from,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::fact_store::Fact;

    fn populated_store() -> FactStore {
        let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        let provenance = Provenance {
            source: "Makefile".to_string(),
            producer: "build-parser".to_string(),
            configuration: None,
            assumptions: vec!["expanded".to_string()],
            ..Default::default()
        };
        store
            .insert(&Fact::BuildTarget {
                name: "build".to_string(),
                makefile: "Makefile".to_string(),
                provenance: provenance.clone(),
            })
            .unwrap();
        store
            .insert(&Fact::Symbol {
                id: "src/lib.rs::f".to_string(),
                name: "f".to_string(),
                kind: "function".to_string(),
                file_path: "src/lib.rs".to_string(),
                provenance,
            })
            .unwrap();
        store
    }

    #[test]
    fn json_export_import_round_trips() {
        let src = populated_store();
        let json = export_json(&src).unwrap();

        let dst = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        let n = import_json(&dst, &json).unwrap();
        assert_eq!(n, 2);
        assert_eq!(export_json(&dst).unwrap(), json);
        assert_eq!(dst.query_by_type("build_target").unwrap().len(), 1);
        assert_eq!(dst.query_by_type("symbol").unwrap().len(), 1);
    }

    #[test]
    fn import_rejects_malformed_input() {
        let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        assert!(import_json(&store, "not json").is_err());
        assert!(import_json(&store, "{}").is_err());
        assert!(import_json(&store, "[{\"fact_type\":\"file\"}]").is_err());
    }

    #[test]
    fn export_empty_store_is_empty_array() {
        let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        assert_eq!(export_json(&store).unwrap(), "[]");
    }

    #[test]
    fn plugin_facts_are_retagged_with_plugin_provenance() {
        let src = populated_store();
        let json = export_json(&src).unwrap();
        let output: serde_json::Value = serde_json::from_str(&json).unwrap();

        let dst = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        let n = import_plugin_facts(&dst, "my-plugin", "1.2.3", "trusted-local", &output).unwrap();
        assert_eq!(n, 2);

        let rows = dst.query_exported(&Default::default()).unwrap();
        assert_eq!(rows.len(), 2);
        for row in &rows {
            assert_eq!(row.provenance.producer, "plugin:my-plugin");
            assert_eq!(row.provenance.producer_version.as_deref(), Some("1.2.3"));
            assert_eq!(row.provenance.source_kind, Some(SourceKind::Plugin));
            assert_eq!(row.provenance.certainty, Certainty::Possible);
            assert!(row
                .provenance
                .assumptions
                .iter()
                .any(|a| a == "trust:trusted-local"));
        }
        // Plugin-declared producer/certainty are overwritten, not trusted.
        assert!(rows.iter().all(|r| r.provenance.producer != "build-parser"));
    }

    #[test]
    fn plugin_facts_reject_non_array_output() {
        let store = FactStore::open(std::path::Path::new(":memory:")).unwrap();
        assert!(import_plugin_facts(
            &store,
            "p",
            "1",
            "trusted-local",
            &serde_json::json!({"pong": true})
        )
        .is_err());
    }
}
