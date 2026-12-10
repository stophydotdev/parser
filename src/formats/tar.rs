use super::archive::{Gathered, MAX_FILES};
use crate::{Document, ParseError, ParseOptions, decode};

const BLOCK: usize = 512;

/// Recognizes a tar archive by the checksum of its first header, which POSIX, GNU and the old
/// V7 format that `make dist` still writes all carry. V7 headers have no magic.
pub(super) fn detect(bytes: &[u8]) -> bool {
    bytes.get(..BLOCK).is_some_and(checksum_matches)
}

/// Converts each document in a tar archive, in archive order, as [`Gathered`] describes. GNU
/// long names and POSIX extended `path` records name the file that follows them. Reading stops
/// at a damaged header, and a file cut short by the end of the archive is left out.
pub(super) fn extract(bytes: &[u8], options: ParseOptions) -> Result<Document, ParseError> {
    let mut gathered = Gathered::default();
    let mut long_name = None;
    let mut files = 0;
    let mut at = 0;
    while let Some(header) = bytes.get(at..at + BLOCK) {
        crate::stop::check(options.stop.as_ref())?;
        if header.iter().all(|&byte| byte == 0) {
            break;
        }
        let Some(size) = size(&header[124..136]).filter(|_| checksum_matches(header)) else {
            if at == 0 {
                return Err(ParseError::InvalidTar);
            }
            break;
        };
        let start = at + BLOCK;
        let Some(data) = start
            .checked_add(size)
            .and_then(|end| bytes.get(start..end))
        else {
            break;
        };
        at = start + size.div_ceil(BLOCK) * BLOCK;
        match header[156] {
            b'L' => long_name = Some(text(data)),
            b'x' => long_name = pax_path(data).or(long_name),
            b'0' | b'\0' | b'7' => {
                files += 1;
                if files > MAX_FILES {
                    gathered.truncated = true;
                    break;
                }
                crate::stop::check(options.stop.as_ref())?;
                let name = long_name.take().unwrap_or_else(|| name(header));
                if let Ok(body) = decode::body(data) {
                    let member = ParseOptions {
                        stop: options.stop.clone(),
                        ..ParseOptions::default()
                    };
                    gathered.add(&name, &body, member)?;
                }
            }
            _ => long_name = None,
        }
    }
    gathered.finish(options.pages)
}

/// Whether a header's bytes add up to its checksum field, which counts as eight spaces.
/// Some old writers summed signed bytes, so either sum matches.
fn checksum_matches(header: &[u8]) -> bool {
    let field = &header[148..156];
    let Some(stored) =
        size(field).filter(|_| field.iter().any(|byte| (b'0'..=b'7').contains(byte)))
    else {
        return false;
    };
    let (mut unsigned, mut signed) = (0usize, 0isize);
    for (index, &byte) in header.iter().enumerate() {
        let byte = if (148..156).contains(&index) {
            b' '
        } else {
            byte
        };
        unsigned += usize::from(byte);
        signed += isize::from(byte.cast_signed());
    }
    stored == unsigned || isize::try_from(stored).is_ok_and(|stored| stored == signed)
}

/// A numeric header field: octal digits, or a big-endian number after a set high bit.
fn size(field: &[u8]) -> Option<usize> {
    if let Some((&first, rest)) = field.split_first()
        && first & 0x80 != 0
    {
        return std::iter::once(first & 0x7f)
            .chain(rest.iter().copied())
            .try_fold(0usize, |size, byte| {
                size.checked_mul(256)?.checked_add(usize::from(byte))
            });
    }
    field
        .iter()
        .copied()
        .skip_while(|&byte| byte == b' ')
        .take_while(|byte| (b'0'..=b'7').contains(byte))
        .try_fold(0usize, |size, digit| {
            size.checked_mul(8)?.checked_add(usize::from(digit - b'0'))
        })
}

/// The path a ustar header names: its prefix field, then its name field.
fn name(header: &[u8]) -> String {
    let (name, prefix) = (text(&header[..100]), text(&header[345..500]));
    if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    }
}

/// A NUL-terminated header field, or a GNU long name, as text.
fn text(field: &[u8]) -> String {
    let end = memchr::memchr(0, field).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end])
        .trim_end_matches('\n')
        .to_owned()
}

/// The `path` of a POSIX extended header, whose records read `<length> <key>=<value>\n`.
fn pax_path(mut records: &[u8]) -> Option<String> {
    let mut path = None;
    while let Some(space) = memchr::memchr(b' ', records) {
        let length: usize = std::str::from_utf8(&records[..space]).ok()?.parse().ok()?;
        let record = records.get(space + 1..length)?;
        if let Some(value) = record.strip_prefix(b"path=") {
            path = Some(text(value));
        }
        records = &records[length..];
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_octal_and_base_256_sizes() {
        assert_eq!(size(b"00000001750\0"), Some(1000));
        assert_eq!(size(b"   1750 \0\0\0\0"), Some(1000));
        assert_eq!(
            size(&[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x03, 0xe8]),
            Some(1000)
        );
        assert_eq!(size(&[0xff; 12]), None);
    }

    #[test]
    fn reads_the_path_of_an_extended_header() {
        assert_eq!(
            pax_path(b"20 mtime=1700000000\n28 path=docs/a long name.md\n").as_deref(),
            Some("docs/a long name.md")
        );
        assert_eq!(pax_path(b"0 path=x\n"), None);
    }
}
