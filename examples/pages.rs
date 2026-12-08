//! Converts every `.html` file in a directory to `<out>/<name>.md` and reports timing.
//!
//! `cargo run --release --example pages -- <html_dir> <urls.tsv> <out_dir> [passes]`
//!
//! `urls.tsv` maps each file name without its extension to the page's URL, one
//! `name<TAB>url` per line. Each page's time is its median over `passes` conversions, and
//! also its fastest, which leaves out pauses when other work shares the machine.

use std::collections::HashMap;
use std::error::Error;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;
use std::{env, fs};

use stophy_parser::{ExtractOptions, extract};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(urls), Some(output)) = (args.next(), args.next(), args.next()) else {
        return Err("usage: pages <html_dir> <urls.tsv> <out_dir> [passes]".into());
    };
    let passes: usize = match args.next() {
        Some(value) => value.to_str().ok_or("invalid pass count")?.parse()?,
        None => 5,
    };
    let urls: HashMap<String, String> = fs::read_to_string(urls)?
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, url)| (name.to_owned(), url.to_owned()))
        .collect();
    let mut pages = Vec::new();
    for entry in fs::read_dir(input)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "html")
        {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or("unnamed page")?
                .to_owned();
            pages.push((name, fs::read(&path)?));
        }
    }
    pages.sort();
    let output = PathBuf::from(output);
    fs::create_dir_all(&output)?;

    let mut failed = 0;
    let mut times = Vec::new();
    for (name, html) in &pages {
        let options = ExtractOptions {
            base_url: urls.get(name).cloned(),
            ..ExtractOptions::default()
        };
        let markdown = extract(html, options.clone()).map_or_else(
            |_| {
                failed += 1;
                String::new()
            },
            |document| {
                document
                    .pages
                    .into_iter()
                    .map(|page| page.markdown)
                    .collect::<Vec<_>>()
                    .join("\n\n")
            },
        );
        fs::write(output.join(format!("{name}.md")), markdown)?;
        let mut samples: Vec<f64> = (0..passes.max(1))
            .map(|_| {
                let start = Instant::now();
                let _ = black_box(extract(black_box(html), options.clone()));
                start.elapsed().as_secs_f64() * 1_000.0
            })
            .collect();
        samples.sort_unstable_by(f64::total_cmp);
        times.push((samples[samples.len() / 2], samples[0]));
    }
    let summary = |pick: fn(&(f64, f64)) -> f64| {
        let mut values: Vec<f64> = times.iter().map(pick).collect();
        values.sort_unstable_by(f64::total_cmp);
        let at = |fraction: f64| values[((values.len() - 1) as f64 * fraction) as usize];
        format!(
            "p50 {:.3} ms, p95 {:.3} ms, max {:.2} ms",
            at(0.5),
            at(0.95),
            at(1.0)
        )
    };
    println!(
        "{} pages, {failed} failed; median per page {}; fastest per page {}",
        times.len(),
        summary(|time| time.0),
        summary(|time| time.1)
    );
    Ok(())
}
