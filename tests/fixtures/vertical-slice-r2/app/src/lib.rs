//! Library for the vertical-slice fixture.
//!
//! Transforms CSV-like `name,amount` records into JSON lines consumed by
//! `scripts/report.py`.

pub mod format;

/// Transform one input record into a JSON line, or `None` if malformed.
pub fn transform_record(line: &str) -> Option<String> {
    let (name, amount) = line.trim().split_once(',')?;
    let amount: f64 = amount.trim().parse().ok()?;
    let name = crate::format::format_name(name, false);
    Some(format!(
        "{{\"name\":\"{}\",\"amount\":{}}}",
        name, amount
    ))
}

/// Transform every record in `input`, skipping malformed lines.
pub fn transform_records(input: &str) -> Vec<String> {
    input.lines().filter_map(transform_record).collect()
}
