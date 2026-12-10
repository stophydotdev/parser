//! `parser <file>` writes the document's Markdown to stdout. Run `parser --help` for options.

use std::io::{Read, Write};
use std::process::ExitCode;
use std::{env, fs, io};

use stophy_parser::{
    AttributeQuery, Format, Images, OutputFormat, ParseError, ParseOptions, page_count, parse,
};

const USAGE: &str = "usage: parser [options] <file | ->

Converts PDF, web pages, Word, PowerPoint, Excel, OpenDocument, RTF, CSV, feeds, EPUB,
text, Markdown, JSON, XML, subtitles, notebooks, web archives (WARC, MHTML), ZIP and tar archives, and
gzip files to Markdown on stdout. `-` reads stdin.

options:
  --pages <a-b>                 convert pages a through b (or one page: --pages 3)
  --input-format <name>         read as pdf, docx, xlsx, pptx, odt, ods, odp, rtf, csv, tsv, feed,
                                html, epub, txt, md, json, xml, srt, vtt, ipynb, zip, tar, warc or mhtml
  --content-type <value>        the Content-Type header the file came with, such as
                                'text/html; charset=windows-1251'
  --formats <list>              what to return, comma-separated: markdown, html (cleaned), rawHtml
                                (as sent), links, images; html and rawHtml show with --json
  --only-main-content <bool>    false converts the whole web page, not just its main content
  --include-tags <css>          convert only web page parts matching the selector (repeatable)
  --exclude-tags <css>          leave out web page parts matching the selector (repeatable)
  --base-url <url>              web page address, for resolving relative links and images
  --chunks <chars>              also split into cited chunks of at most that many characters (shown
                                with --json)
  --images <mode>               link (default), inline to keep data: images, or omit
  --max-output-bytes <bytes>    fail once the parsed page or the output would pass this size
  --attribute <css@name>        read attribute `name` of every element matching the selector in the
                                converted content, such as 'a.download@href' (repeatable; --json)
  --json                        print the whole result as JSON: pages, metadata, links, images, outline
  --page-count                  print only the number of pages, reading as little as the format allows
  -h, --help                    show this help";

enum Output {
    Markdown,
    Json,
    PageCount,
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
    let mut options = ParseOptions::default();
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
            "--input-format" => options.input_format = Some(format(&value()?)?),
            "--content-type" => options.content_type = Some(value()?),
            "--formats" => options.formats = formats(&value()?)?,
            "--only-main-content" => {
                options.only_main_content = match value()?.as_str() {
                    "true" => true,
                    "false" => false,
                    other => {
                        return Err(format!(
                            "--only-main-content takes true or false, not `{other}`"
                        ));
                    }
                };
            }
            "--include-tags" => options.include_tags.push(value()?),
            "--exclude-tags" => options.exclude_tags.push(value()?),
            "--base-url" => options.base_url = Some(value()?),
            "--chunks" => {
                let size = value()?;
                let size = size
                    .parse()
                    .map_err(|_| format!("--chunks takes a number, not `{size}`"))?;
                options.chunk_chars = Some(size);
            }
            "--images" => {
                options.images = match value()?.as_str() {
                    "link" => Images::Link,
                    "inline" => Images::Inline,
                    "omit" => Images::Omit,
                    other => {
                        return Err(format!(
                            "--images takes link, inline or omit, not `{other}`"
                        ));
                    }
                };
            }
            "--max-output-bytes" => {
                let size = value()?;
                let size = size
                    .parse()
                    .map_err(|_| format!("--max-output-bytes takes a number, not `{size}`"))?;
                options.max_output_bytes = Some(size);
            }
            "--attribute" => {
                let query = value()?;
                let (selector, attribute) = query
                    .rsplit_once('@')
                    .ok_or(format!("--attribute takes selector@name, not `{query}`"))?;
                options.attributes.push(AttributeQuery {
                    selector: selector.to_owned(),
                    attribute: attribute.to_owned(),
                });
            }
            "--json" => output = Output::Json,
            "--page-count" => output = Output::PageCount,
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
    let failed = |error: ParseError| format!("{path}: {error}");
    let text = match output {
        Output::PageCount => page_count(&bytes, options.input_format)
            .map_err(failed)?
            .to_string(),
        Output::Json => {
            let document = parse(&bytes, options).map_err(failed)?;
            serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?
        }
        Output::Markdown => parse(&bytes, options)
            .map_err(failed)?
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

fn formats(list: &str) -> Result<Vec<OutputFormat>, String> {
    list.split(',')
        .map(|name| match name.trim() {
            "markdown" => Ok(OutputFormat::Markdown),
            "html" => Ok(OutputFormat::Html),
            "rawHtml" => Ok(OutputFormat::RawHtml),
            "links" => Ok(OutputFormat::Links),
            "images" => Ok(OutputFormat::Images),
            other => Err(format!(
                "--formats takes markdown, html, rawHtml, links or images, not `{other}`"
            )),
        })
        .collect()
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
