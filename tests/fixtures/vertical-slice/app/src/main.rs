//! Binary entry point: reads records on stdin, writes JSON lines on stdout.

use std::io::{self, BufRead, Write};

mod gen;

fn main() -> io::Result<()> {
    eprintln!("{}", gen::GREETING);
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let line = line?;
        if let Some(json) = vertical_slice::transform_record(&line) {
            writeln!(out, "{json}")?;
        }
    }
    Ok(())
}
