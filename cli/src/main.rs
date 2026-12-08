//! `parser <file>` writes the document's Markdown to stdout. Run `parser --help` for options.

use std::io::{Read, Write};
use std::process::ExitCode;
use std::{env, fs, io};

use stophy_parser::{ExtractOptions, Format, extract};

const USAGE: &str = "usage: parser [options] <file | ->

Converts PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB,
text, Markdown, JSON, XML, subtitles, notebooks, web archives (WARC, MHTML), ZIP and tar archives, and
gzip files to Markdown on stdout. `-` reads stdin.

options:
  --pages <a-b>       convert pages a through b (or one page: --pages 3)
  --format <name>     read as pdf, docx, xlsx, pptx, odt, ods, odp, rtf, csv, tsv, feed, html, epub,
                      txt, md, json, xml, srt, vtt, ipynb, zip, tar, warc or mhtml
  --base-url <url>    web page address, for resolving relative links and images
  --whole-page        convert the whole web page, not just its main content
  --include <css>     convert only web page parts matching the selector (repeatable)
  --exclude <css>     leave out web page parts matching the selector (repeatable)
  --html              also produce cleaned HTML (shown with --json)
  --chunks <chars>    also split into cited chunks of about that many characters (shown with --json)
  --json              print the whole result as JSON: pages, metadata, links, images, outline
  -h, --help          show this help";

enum Output {
    Markdown,
    Json,
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("parser: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<String>) -> Result<(), String> {
    let mut options = ExtractOptions::default();
    let mut output = Output::Markdown;
    let mut path = None;
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(format!("{argument} needs a value"));
        match argument.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--pages" => options.pages = Some(pages(&value()?)?),
            "--format" => options.format = Some(format(&value()?)?),
            "--base-url" => options.base_url = Some(value()?),
            "--include" => options.include.push(value()?),
            "--exclude" => options.exclude.push(value()?),
            "--whole-page" => options.whole_page = true,
            "--html" => options.cleaned_html = true,
            "--chunks" => {
                let size = value()?;
                let size = size
                    .parse()
                    .map_err(|_| format!("--chunks takes a number, not `{size}`"))?;
                options.chunk_chars = Some(size);
            }
            "--json" => output = Output::Json,
            _ if path.is_none() && (argument == "-" || !argument.starts_with('-')) => {
                path = Some(argument);
            }
            _ => return Err(format!("unexpected argument `{argument}`\n\n{USAGE}")),
        }
    }
    let path = path.ok_or(USAGE)?;
    let bytes = if path == "-" {
        let mut bytes = Vec::new();
        io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        bytes
    } else {
        fs::read(&path).map_err(|error| format!("{path}: {error}"))?
    };
    let document = extract(&bytes, options).map_err(|error| format!("{path}: {error}"))?;
    let text = match output {
        Output::Json => {
            serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?
        }
        Output::Markdown => document
            .pages
            .iter()
            .map(|page| page.markdown.as_str())
            .filter(|markdown| !markdown.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
    };
    writeln!(io::stdout().lock(), "{text}").map_err(|error| error.to_string())
}

fn pages(range: &str) -> Result<std::ops::RangeInclusive<usize>, String> {
    let number = |text: &str| {
        text.trim()
            .parse::<usize>()
            .map_err(|_| format!("--pages takes a page or a range like 2-4, not `{range}`"))
    };
    match range.split_once('-') {
        Some((start, end)) => Ok(number(start)?..=number(end)?),
        None => number(range).map(|page| page..=page),
    }
}

fn format(name: &str) -> Result<Format, String> {
    Ok(match name.to_ascii_lowercase().as_str() {
        "pdf" => Format::Pdf,
        "docx" => Format::Docx,
        "xlsx" => Format::Xlsx,
        "pptx" => Format::Pptx,
        "odt" => Format::Odt,
        "ods" => Format::Ods,
        "odp" => Format::Odp,
        "rtf" => Format::Rtf,
        "csv" => Format::Csv,
        "tsv" => Format::Tsv,
        "feed" | "rss" | "atom" | "sitemap" => Format::Feed,
        "html" | "web" => Format::Html,
        "epub" => Format::Epub,
        "txt" | "text" => Format::Text,
        "md" | "markdown" => Format::Markdown,
        "json" => Format::Json,
        "xml" => Format::Xml,
        "srt" | "vtt" | "subtitles" => Format::Subtitles,
        "ipynb" | "notebook" => Format::Notebook,
        "zip" => Format::Zip,
        "tar" | "tgz" => Format::Tar,
        "warc" => Format::Warc,
        "mhtml" | "mht" => Format::Mhtml,
        _ => return Err(format!("unknown format `{name}`\n\n{USAGE}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_page_ranges_and_single_pages() {
        assert_eq!(pages("2-4"), Ok(2..=4));
        assert_eq!(pages(" 3 "), Ok(3..=3));
        assert!(pages("two").is_err());
        assert!(pages("1-").is_err());
    }

    #[test]
    fn names_every_format() {
        for name in [
            "pdf", "DOCX", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "csv", "tsv", "rss", "html",
            "warc", "mht", "tgz",
        ] {
            assert!(format(name).is_ok(), "{name}");
        }
        assert!(format("exe").is_err());
    }
}
