//! Parsing for `cfg(...)` predicate expressions (roadmap 2.7).
//!
//! Rust and Cargo use the same predicate grammar for `#[cfg(...)]` and
//! `target.'cfg(...)'` tables. This module parses the expression into a
//! [`CfgPredicate`] tree and lowers it to the positive constraint set a
//! [`Variant`] can represent.
//!
//! # Constraint encoding
//!
//! `Variant::features` carries cfg atoms as well as Cargo feature flags:
//!
//! - `feature = "serde"` lowers to `serde`, matching Cargo's feature name.
//! - Other `key = "value"` predicates lower to `key=value`.
//! - Bare flags (`unix`, `test`, ...) lower to the flag name.
//! - `all(...)` is flattened into its conjuncts.
//! - `any(...)` and `not(...)` are not expressible as a positive subset
//!   constraint, so they lower to one canonical opaque atom (for example
//!   `any(unix,windows)`). Facts gated by those predicates only match a
//!   configuration that asserts the same opaque atom — conservative, but
//!   never wrong.

use std::collections::BTreeSet;

use crate::variant::Variant;

/// A parsed `cfg(...)` predicate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfgPredicate {
    /// Bare flag: `unix`, `test`, `feature` (without `= "..."`).
    Flag(String),
    /// `key = "value"` predicate (`feature = "serde"`, `target_os = "linux"`).
    KeyValue { key: String, value: String },
    /// `all(p1, p2, ...)`.
    All(Vec<CfgPredicate>),
    /// `any(p1, p2, ...)`.
    Any(Vec<CfgPredicate>),
    /// `not(p)`.
    Not(Box<CfgPredicate>),
}

impl CfgPredicate {
    /// Canonical text for this predicate, used for opaque `any`/`not`
    /// constraint atoms. Deterministic for equal predicates.
    pub fn canonical(&self) -> String {
        match self {
            CfgPredicate::Flag(name) => name.clone(),
            CfgPredicate::KeyValue { key, value } => format!("{key}={value}"),
            CfgPredicate::All(parts) => format!("all({})", join_canonical(parts)),
            CfgPredicate::Any(parts) => format!("any({})", join_canonical(parts)),
            CfgPredicate::Not(inner) => format!("not({})", inner.canonical()),
        }
    }
}

fn join_canonical(parts: &[CfgPredicate]) -> String {
    parts
        .iter()
        .map(CfgPredicate::canonical)
        .collect::<Vec<_>>()
        .join(",")
}

/// Positive cfg atoms required by `pred`, encoded for `Variant::features`.
pub fn constraints(pred: &CfgPredicate) -> BTreeSet<String> {
    match pred {
        CfgPredicate::Flag(name) => BTreeSet::from([name.clone()]),
        CfgPredicate::KeyValue { key, value } => {
            if key == "feature" {
                BTreeSet::from([value.clone()])
            } else {
                BTreeSet::from([format!("{key}={value}")])
            }
        }
        CfgPredicate::All(parts) => parts.iter().flat_map(constraints).collect(),
        CfgPredicate::Any(_) | CfgPredicate::Not(_) => BTreeSet::from([pred.canonical()]),
    }
}

/// Parse the inside of a `cfg(...)` expression (without the `cfg(` and `)`).
/// Returns `None` for malformed input.
pub fn parse_cfg_expr(input: &str) -> Option<CfgPredicate> {
    let mut parser = Parser {
        input,
        pos: 0,
        len: input.len(),
    };
    parser.skip_ws();
    let pred = parser.parse_pred()?;
    parser.skip_ws();
    if parser.pos == parser.len {
        Some(pred)
    } else {
        None
    }
}

/// Derive a [`Variant`] from a `cfg(...)` expression. The returned variant
/// constrains only `features` (the cfg-atom encoding above); scalar
/// dimensions stay unconstrained.
pub fn variant_from_expr(expr: &str) -> Option<Variant> {
    let pred = parse_cfg_expr(expr)?;
    let features = constraints(&pred);
    if features.is_empty() {
        return None;
    }
    Some(Variant {
        features,
        ..Variant::default()
    })
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
    len: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.input.get(self.pos..)?.chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.bump();
        }
    }

    fn eat(&mut self, expected: char) -> bool {
        self.skip_ws();
        if self.peek() == Some(expected) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn parse_ident(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            self.bump();
        }
        if self.pos == start {
            None
        } else {
            Some(self.input[start..self.pos].to_string())
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() != Some('"') {
            return None;
        }
        self.bump();
        let mut out = String::new();
        loop {
            match self.bump()? {
                '"' => return Some(out),
                '\\' => match self.bump()? {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
    }

    fn parse_value(&mut self) -> Option<String> {
        self.skip_ws();
        if self.peek() == Some('"') {
            self.parse_string()
        } else {
            self.parse_ident()
        }
    }

    fn parse_pred(&mut self) -> Option<CfgPredicate> {
        self.skip_ws();
        let ident = self.parse_ident()?;
        self.skip_ws();
        if self.peek() == Some('(') {
            return match ident.as_str() {
                "all" | "any" => {
                    self.bump();
                    let mut parts = Vec::new();
                    loop {
                        parts.push(self.parse_pred()?);
                        self.skip_ws();
                        if self.eat(')') {
                            break;
                        }
                        if !self.eat(',') {
                            return None;
                        }
                    }
                    if parts.is_empty() {
                        return None;
                    }
                    Some(if ident == "all" {
                        CfgPredicate::All(parts)
                    } else {
                        CfgPredicate::Any(parts)
                    })
                }
                "not" => {
                    self.bump();
                    let inner = self.parse_pred()?;
                    if self.eat(')') {
                        Some(CfgPredicate::Not(Box::new(inner)))
                    } else {
                        None
                    }
                }
                _ => None,
            };
        }

        if self.eat('=') {
            let value = self.parse_value()?;
            Some(CfgPredicate::KeyValue { key: ident, value })
        } else {
            Some(CfgPredicate::Flag(ident))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_predicates() {
        assert_eq!(
            parse_cfg_expr("feature = \"serde\"").unwrap(),
            CfgPredicate::KeyValue {
                key: "feature".to_string(),
                value: "serde".to_string()
            }
        );
        assert_eq!(
            parse_cfg_expr("target_os = \"linux\"").unwrap(),
            CfgPredicate::KeyValue {
                key: "target_os".to_string(),
                value: "linux".to_string()
            }
        );
        assert_eq!(
            parse_cfg_expr("unix").unwrap(),
            CfgPredicate::Flag("unix".to_string())
        );
    }

    #[test]
    fn all_flattens_into_constraints() {
        let variant =
            variant_from_expr("all(unix, feature = \"serde\", target_os = \"linux\")").unwrap();
        assert_eq!(
            variant.features,
            BTreeSet::from([
                "unix".to_string(),
                "serde".to_string(),
                "target_os=linux".to_string()
            ])
        );
        assert!(variant.platform.is_none());
    }

    #[test]
    fn any_and_not_become_opaque_atoms() {
        let any = variant_from_expr("any(unix, windows)").unwrap();
        assert_eq!(
            any.features,
            BTreeSet::from(["any(unix,windows)".to_string()])
        );
        let not = variant_from_expr("not(test)").unwrap();
        assert_eq!(not.features, BTreeSet::from(["not(test)".to_string()]));
    }

    #[test]
    fn rejects_malformed_expressions() {
        assert!(parse_cfg_expr("").is_none());
        assert!(parse_cfg_expr("all(").is_none());
        assert!(parse_cfg_expr("feature =").is_none());
        assert!(parse_cfg_expr("unknown(unix)").is_none());
        assert!(parse_cfg_expr("unix trailing").is_none());
    }
}
