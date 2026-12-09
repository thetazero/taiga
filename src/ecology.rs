//! Draws what eats what.

use std::io::{Error, Result, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// Draw the flowchart to a file, in the format that its name ends with, with Graphviz.
pub fn draw(file: &str) -> Result<()> {
    let format = Path::new(file).extension().and_then(|e| e.to_str()).unwrap_or("svg");
    let mut dot = Command::new("dot")
        .args([&format!("-T{format}"), "-o", file])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| Error::new(error.kind(), format!("Graphviz's dot: {error}")))?;
    // Taken, so that it's closed and dot sees the end.
    if let Some(mut input) = dot.stdin.take() {
        input.write_all(taiga_sim::species::report::flowchart().as_bytes())?;
    }
    if dot.wait()?.success() { Ok(()) } else { Err(Error::other("Graphviz failed")) }
}
