//! Converts one document of any format to Markdown on stdout and reports the conversion time on stderr.
//!
//! `cargo run --release --example convert -- <file>`

use std::error::Error;
use std::time::Instant;
use std::{env, fs};

use stophy_parser::{ExtractOptions, extract};

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args_os().nth(1).ok_or("usage: convert <file>")?;
    let bytes = fs::read(&path)?;
    let start = Instant::now();
    let document = extract(&bytes, ExtractOptions::default())?;
    let pages: Vec<&str> = document
        .pages
        .iter()
        .map(|page| page.markdown.as_str())
        .collect();
    let markdown = pages.join("\n\n");
    let milliseconds = start.elapsed().as_secs_f64() * 1_000.0;
    eprintln!("converted {} in {milliseconds:.2}ms", path.display());
    println!("{markdown}");
    Ok(())
}
