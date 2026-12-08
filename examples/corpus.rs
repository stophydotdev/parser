//! Converts every supported document in a directory to `<out>/<name>.md` and reports timing.
//!
//! `cargo run --release --example corpus -- <document_dir> <out_dir> [timed_passes]`

use std::error::Error;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;
use std::{env, fs};

use stophy_parser::{ExtractOptions, Format, extract};

fn markdown(pdf: &[u8]) -> Option<String> {
    let document = extract(pdf, ExtractOptions::default()).ok()?;
    let pages: Vec<&str> = document
        .pages
        .iter()
        .map(|page| page.markdown.as_str())
        .collect();
    Some(pages.join("\n\n"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        return Err("usage: corpus <document_dir> <out_dir> [timed_passes]".into());
    };
    let passes = match args.next() {
        Some(value) => value.to_str().ok_or("invalid pass count")?.parse()?,
        None => 0,
    };
    let mut documents = Vec::new();
    for entry in fs::read_dir(input)? {
        let path = entry?.path();
        let bytes = fs::read(&path)?;
        if Format::detect(&bytes).is_some() {
            let name = path.file_stem().ok_or("unnamed document")?.to_owned();
            documents.push((name, bytes));
        }
    }
    documents.sort();
    let output = PathBuf::from(output);
    fs::create_dir_all(&output)?;

    let mut failed = 0;
    let mut times = Vec::new();
    for (name, pdf) in &documents {
        let start = Instant::now();
        let converted = markdown(pdf);
        times.push(start.elapsed().as_secs_f64() * 1_000.0);
        failed += usize::from(converted.is_none());
        let mut file = output.join(name);
        file.set_extension("md");
        fs::write(file, converted.unwrap_or_default())?;
    }
    times.sort_unstable_by(f64::total_cmp);
    let percentile = |fraction: f64| times[((times.len() - 1) as f64 * fraction) as usize];
    print!(
        "{} documents, {failed} failed, per document p50 {:.2} ms, p95 {:.2} ms, max {:.1} ms",
        documents.len(),
        percentile(0.5),
        percentile(0.95),
        percentile(1.0)
    );

    let mut totals = Vec::new();
    for _ in 0..passes {
        let start = Instant::now();
        for (_, pdf) in &documents {
            black_box(markdown(black_box(pdf)));
        }
        totals.push(start.elapsed().as_secs_f64());
    }
    totals.sort_unstable_by(f64::total_cmp);
    if let Some(median) = totals.get(totals.len() / 2) {
        print!(", corpus median {median:.3} s over {passes} passes");
    }
    println!();
    Ok(())
}
