//! Measures web page conversion throughput, peak memory and allocations.
//!
//! `cargo run --release --example throughput -- <html_dir> <urls.tsv> [options]`
//!
//! - `--threads N` parses on N threads at once (default: every core).
//! - `--rounds N` has each thread convert every page N times (default 3); 0 skips timing.
//! - `--allocations` first converts every page once on one thread and reports allocations
//!   and bytes allocated per page. A reallocation counts as an allocation of its new size.
//! - `--budget N` fails when allocations per page exceed N by more than 10%.
//!
//! `urls.tsv` maps each file name without its extension to the page's URL, one
//! `name<TAB>url` per line. Allocation counts do not depend on timing or the machine,
//! so they can gate CI; pages per second and peak memory do.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::error::Error;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;
use std::{env, fs, thread};

use stophy_parser::{ParseOptions, parse};

struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

impl Counting {
    fn record(size: usize) {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(size as u64, Ordering::Relaxed);
        }
    }
}

#[expect(
    unsafe_code,
    reason = "a global allocator is an unsafe trait; this one only forwards to System"
)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::record(new_size);
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Settings {
    threads: usize,
    rounds: usize,
    allocations: bool,
    budget: Option<f64>,
}

fn settings(mut args: impl Iterator<Item = String>) -> Result<Settings, Box<dyn Error>> {
    let mut settings = Settings {
        threads: thread::available_parallelism()?.get(),
        rounds: 3,
        allocations: false,
        budget: None,
    };
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--threads" => settings.threads = value()?.parse()?,
            "--rounds" => settings.rounds = value()?.parse()?,
            "--allocations" => settings.allocations = true,
            "--budget" => settings.budget = Some(value()?.parse()?),
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    settings.threads = settings.threads.max(1);
    Ok(settings)
}

struct Page {
    html: Vec<u8>,
    options: ParseOptions,
}

fn load(directory: &str, urls: &str) -> Result<Vec<Page>, Box<dyn Error>> {
    let urls: HashMap<String, String> = fs::read_to_string(urls)?
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, url)| (name.to_owned(), url.to_owned()))
        .collect();
    let mut pages = Vec::new();
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "html")
        {
            let name = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or("unnamed page")?;
            let options = ParseOptions {
                base_url: urls.get(name).cloned(),
                ..ParseOptions::default()
            };
            pages.push((name.to_owned(), fs::read(&path)?, options));
        }
    }
    pages.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(pages
        .into_iter()
        .map(|(_, html, options)| Page { html, options })
        .collect())
}

fn peak_memory_mib() -> Option<f64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib / 1024.0)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let (Some(directory), Some(urls)) = (args.next(), args.next()) else {
        return Err("usage: throughput <html_dir> <urls.tsv> [--threads N] [--rounds N] [--allocations] [--budget N]".into());
    };
    let settings = settings(args)?;
    let pages = load(&directory, &urls)?;
    if pages.is_empty() {
        return Err("no .html pages found".into());
    }
    let count = pages.len() as f64;
    println!("{} pages", pages.len());

    if settings.allocations {
        COUNTING.store(true, Ordering::Relaxed);
        for page in &pages {
            drop(black_box(parse(
                black_box(&page.html),
                page.options.clone(),
            )));
        }
        COUNTING.store(false, Ordering::Relaxed);
        let per_page = ALLOCATIONS.load(Ordering::Relaxed) as f64 / count;
        let bytes = BYTES.load(Ordering::Relaxed) as f64 / count;
        println!(
            "allocations per page {per_page:.1}, bytes allocated per page {:.1} KiB",
            bytes / 1024.0
        );
        if let Some(budget) = settings.budget {
            let limit = budget * 1.1;
            if per_page > limit {
                return Err(format!(
                    "allocations per page {per_page:.1} exceed the budget {budget} by more than 10% (limit {limit:.1})"
                )
                .into());
            }
            println!("within the budget of {budget} (limit {limit:.1})");
        }
    }

    if settings.rounds > 0 {
        let start = Instant::now();
        thread::scope(|scope| {
            for _ in 0..settings.threads {
                scope.spawn(|| {
                    for _ in 0..settings.rounds {
                        for page in &pages {
                            drop(black_box(parse(
                                black_box(&page.html),
                                page.options.clone(),
                            )));
                        }
                    }
                });
            }
        });
        let seconds = start.elapsed().as_secs_f64();
        let converted = count * (settings.threads * settings.rounds) as f64;
        println!(
            "{} threads: {:.0} pages/s, {:.3} ms per page per thread",
            settings.threads,
            converted / seconds,
            seconds * 1_000.0 * settings.threads as f64 / converted
        );
    }
    if let Some(peak) = peak_memory_mib() {
        println!("peak RSS {peak:.1} MiB");
    }
    Ok(())
}
