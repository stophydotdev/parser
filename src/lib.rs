//! Documents into page-cited Markdown for AI tools.
//!
//! ```no_run
//! let document = parser::parse_file("report.pdf", &parser::Options::new())?;
//! for page in &document.pages {
//!     println!("page {}\n{}", page.number, page.content);
//! }
//! # Ok::<(), parser::Error>(())
//! ```

#[cfg(feature = "html")]
mod decode;
mod document;
mod error;
mod formats;
mod model;
mod options;
mod render;

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub use document::{Document, Page};
pub use error::Error;
pub use formats::{Format, parse};
pub use options::{Options, Output};

/// The largest file [`parse_file`] reads: 1 GiB.
const MAX_FILE_BYTES: u64 = 1 << 30;

/// Reads a file and converts it as [`parse`] does. A file larger than 1 GiB is refused
/// with [`Error::TooLarge`] before it is read.
pub fn parse_file(path: impl AsRef<Path>, options: &Options) -> Result<Document, Error> {
    let io = |error: std::io::Error| Error::Io(error.kind());
    let file = File::open(path).map_err(io)?;
    let size = file.metadata().map_err(io)?.len();
    if size > MAX_FILE_BYTES {
        return Err(Error::TooLarge);
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(Error::TooLarge);
    }
    parse(&bytes, options)
}
