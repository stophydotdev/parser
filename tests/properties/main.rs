//! Properties that every past fix must keep, checked on generated documents.

mod chunks;
mod docx;
mod hostile;
mod html;
mod json;
mod mutation;
mod office;
mod pdf;

use std::io::{Cursor, Write};

use stophy_parser::{Document, Format, ParseOptions, parse};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

fn zip(files: &[(&str, String)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(content.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn as_format(format: Format) -> ParseOptions {
    ParseOptions {
        input_format: Some(format),
        ..ParseOptions::default()
    }
}

fn markdown(document: &Document) -> String {
    let pages: Vec<&str> = document
        .pages
        .iter()
        .map(|page| page.markdown.as_str())
        .collect();
    pages.join("\n\n")
}

/// Markdown with backslash escapes removed, as a reader sees it.
fn unescaped(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut chars = markdown.chars().peekable();
    while let Some(ch) = chars.next() {
        match chars.peek() {
            Some(&next) if ch == '\\' && next.is_ascii_punctuation() => {
                out.push(next);
                chars.next();
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Escapes text for an XML element or attribute.
fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Whether every needle appears in the haystack, each after the one before.
fn in_order(haystack: &str, needles: &[String]) -> bool {
    let mut rest = haystack;
    needles
        .iter()
        .all(|needle| match rest.find(needle.as_str()) {
            Some(at) => {
                rest = &rest[at + needle.len()..];
                true
            }
            None => false,
        })
}

fn parsed(bytes: &[u8], options: ParseOptions) -> Document {
    parse(bytes, options).expect("generated document should convert")
}
