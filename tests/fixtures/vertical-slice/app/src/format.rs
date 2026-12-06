//! Name formatting helpers for the vertical-slice fixture.

/// Uppercase a record name for display in reports.
pub fn format_name(name: &str) -> String {
    name.trim().to_uppercase()
}
