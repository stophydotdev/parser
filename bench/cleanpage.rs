//! Runs Stophy's cleanpage crate over a directory of `.html` files for comparison.
//!
//! `bench/articles.sh` builds this against a stophy-api checkout named by `STOPHY_API`.
//! Arguments match the `pages` example: `<html_dir> <urls.tsv> <out_dir> [passes]`.

use std::collections::HashMap;
use std::error::Error;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;
use std::{env, fs};

fn read(html: &str, url: &url::Url, filters: &cleanpage::Filters) -> Option<String> {
    cleanpage::read_page(
        html,
        url,
        cleanpage::ReadOptions {
            filters,
            main_only: true,
            html: false,
            markdown: true,
            links: false,
            images: false,
            image_urls: false,
            keep_data_images: false,
            meta_tags: Some(&[]),
            max_output_bytes: 64 << 20,
            cancelled: &|| false,
        },
    )
    .ok()?
    .markdown
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let (Some(input), Some(urls), Some(output)) = (args.next(), args.next(), args.next()) else {
        return Err("usage: cleanpage <html_dir> <urls.tsv> <out_dir> [passes]".into());
    };
    let passes: usize = args.next().map_or(Ok(5), |value| value.parse())?;
    let urls: HashMap<String, String> = fs::read_to_string(urls)?
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, url)| (name.to_owned(), url.to_owned()))
        .collect();
    let output = PathBuf::from(output);
    fs::create_dir_all(&output)?;
    let filters = cleanpage::Filters::default();
    let fallback = url::Url::parse("https://example.com/")?;
    let mut times = Vec::new();
    let mut failed = 0;
    let mut paths: Vec<PathBuf> = fs::read_dir(input)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    paths.sort();
    for path in paths {
        if path.extension().is_none_or(|extension| extension != "html") {
            continue;
        }
        let name = path.file_stem().and_then(|stem| stem.to_str()).ok_or("unnamed page")?;
        let html = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        let url = urls
            .get(name)
            .and_then(|url| url::Url::parse(url).ok())
            .unwrap_or_else(|| fallback.clone());
        let markdown = read(&html, &url, &filters);
        failed += usize::from(markdown.is_none());
        fs::write(output.join(format!("{name}.md")), markdown.unwrap_or_default())?;
        let mut samples: Vec<f64> = (0..passes.max(1))
            .map(|_| {
                let start = Instant::now();
                black_box(read(black_box(&html), &url, &filters));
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
