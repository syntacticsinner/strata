//! Name formatting helpers for the vertical-slice fixture.

/// Uppercase a record name for display in reports.
pub fn format_name(name: &str, punctuation: bool) -> String {
    let upper = name.trim().to_uppercase();
    if punctuation {
        format!("{upper}!")
    } else {
        upper
    }
}
