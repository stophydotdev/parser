use std::env;
use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

use stophy_parser::{ExtractOptions, extract};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1).filter(|arg| arg != "--bench");
    let Some(path) = args.next() else {
        println!("Usage: cargo bench --bench extraction -- <file.pdf> [last_page]");
        return Ok(());
    };
    let pages = args
        .next()
        .as_deref()
        .map(|value| {
            value
                .to_str()
                .ok_or("expected a page number")?
                .parse::<usize>()
                .map(|last| 1..=last)
                .map_err(|_| "invalid page number")
        })
        .transpose()?;
    if args.next().is_some() {
        return Err("expected only a PDF path and an optional ending page".into());
    }
    let pdf = fs::read(path)?;
    let options = ExtractOptions {
        pages,
        ..ExtractOptions::default()
    };
    let pages = extract(&pdf, options.clone())?.pages.len();
    let mut times = [0.0; 30];
    for time in &mut times {
        let start = Instant::now();
        black_box(extract(black_box(&pdf), options.clone())?);
        *time = start.elapsed().as_secs_f64() * 1_000.0;
    }
    times.sort_unstable_by(f64::total_cmp);
    let p50 = f64::midpoint(times[14], times[15]);
    let p95 = times[28];
    println!("{pages} pages, 30 samples, p50 {p50:.1} ms, p95 {p95:.1} ms");
    Ok(())
}
