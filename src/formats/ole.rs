use crate::ParseError;

/// The signature of an OLE compound file, the container of old binary Word, Excel and
/// PowerPoint files and of password-encrypted Office files.
const SIGNATURE: &[u8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1";
/// The name a directory entry gives the stream that holds an encrypted Office file's package,
/// in UTF-16LE with its terminating NUL.
const ENCRYPTED_PACKAGE: &[u8] = b"E\0n\0c\0r\0y\0p\0t\0e\0d\0P\0a\0c\0k\0a\0g\0e\0\0\0";
/// Directory sectors searched, which also ends a chain that loops. An encrypted Office file's
/// directory has eleven entries, three 512-byte sectors, and names its package in the first.
const MAX_DIRECTORY_SECTORS: usize = 16;
/// Sector-table sectors the header lists. A file of 512-byte sectors over about 7 MB lists the
/// rest in a chain that is not followed, so a directory placed past that point is searched in
/// its first sector only.
const HEADER_TABLE_SECTORS: usize = 109;
const ENTRY_BYTES: usize = 128;
const SECTOR_SHIFT_AT: usize = 0x1e;
const FIRST_DIRECTORY_SECTOR_AT: usize = 0x30;
const HEADER_TABLE_AT: usize = 0x4c;

/// The error for an OLE compound file: [`ParseError::Protected`] when its directory names an
/// encrypted package, else [`ParseError::LegacyOffice`]. `None` for any other bytes.
pub(super) fn error(bytes: &[u8]) -> Option<ParseError> {
    bytes.starts_with(SIGNATURE).then(|| {
        if names_encrypted_package(bytes) {
            ParseError::Protected
        } else {
            ParseError::LegacyOffice
        }
    })
}

/// Searches the directory sector by sector, from the header's first directory sector along
/// the chain the sector table records.
fn names_encrypted_package(bytes: &[u8]) -> bool {
    let Some(sector_bytes) = u16_at(bytes, SECTOR_SHIFT_AT)
        .filter(|shift| matches!(shift, 9 | 12))
        .map(|shift| 1_usize << shift)
    else {
        return false;
    };
    let sector = |number: u32| {
        let start = usize::try_from(number)
            .ok()?
            .checked_add(1)?
            .checked_mul(sector_bytes)?;
        bytes.get(start..start.checked_add(sector_bytes)?)
    };
    let next = |number: u32| {
        let per_sector = sector_bytes / 4;
        let index = usize::try_from(number).ok()?;
        let table = index / per_sector;
        if table >= HEADER_TABLE_SECTORS {
            return None;
        }
        u32_at(
            sector(u32_at(bytes, HEADER_TABLE_AT + 4 * table)?)?,
            index % per_sector * 4,
        )
    };
    let mut number = u32_at(bytes, FIRST_DIRECTORY_SECTOR_AT);
    for _ in 0..MAX_DIRECTORY_SECTORS {
        let Some(directory) = number.and_then(sector) else {
            return false;
        };
        if directory
            .as_chunks::<ENTRY_BYTES>()
            .0
            .iter()
            .any(|entry| entry.starts_with(ENCRYPTED_PACKAGE))
        {
            return true;
        }
        number = number.and_then(next);
    }
    false
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes
        .get(at..)?
        .first_chunk()
        .copied()
        .map(u16::from_le_bytes)
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..)?
        .first_chunk()
        .copied()
        .map(u32::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Format, ParseOptions, parse};

    const END_OF_CHAIN: u32 = 0xffff_fffe;

    /// A compound file with 512-byte sectors: the header, a two-sector directory chained
    /// through sectors 0 and 2, and the sector table in sector 1. `names` fill the directory.
    fn compound(names: &[&str]) -> Vec<u8> {
        let mut file = vec![0; 4 * 512];
        file[..8].copy_from_slice(SIGNATURE);
        file[SECTOR_SHIFT_AT..][..2].copy_from_slice(&9_u16.to_le_bytes());
        file[FIRST_DIRECTORY_SECTOR_AT..][..4].copy_from_slice(&0_u32.to_le_bytes());
        file[HEADER_TABLE_AT..][..4].copy_from_slice(&1_u32.to_le_bytes());
        let table = 2 * 512;
        file[table..table + 4].copy_from_slice(&2_u32.to_le_bytes());
        file[table + 8..table + 12].copy_from_slice(&END_OF_CHAIN.to_le_bytes());
        let entries = [512..1024, 1536..2048]
            .into_iter()
            .flat_map(|sector| sector.step_by(ENTRY_BYTES));
        for (name, at) in names.iter().zip(entries) {
            let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            file[at..at + utf16.len()].copy_from_slice(&utf16);
        }
        file
    }

    #[test]
    fn an_old_binary_office_file_says_so() {
        assert_eq!(
            parse(SIGNATURE, ParseOptions::default()),
            Err(ParseError::LegacyOffice)
        );
        let word = compound(&["Root Entry", "WordDocument", "1Table"]);
        assert_eq!(
            parse(&word, ParseOptions::default()),
            Err(ParseError::LegacyOffice)
        );
        assert_eq!(error(b"%PDF-1.7"), None);
    }

    #[test]
    fn an_encrypted_package_in_any_directory_sector_is_protected() {
        let first = compound(&["Root Entry", "EncryptedPackage"]);
        assert_eq!(error(&first), Some(ParseError::Protected));
        let second = compound(&[
            "Root Entry",
            "\u{6}DataSpaces",
            "Version",
            "DataSpaceMap",
            "EncryptedPackage",
        ]);
        assert_eq!(
            parse(&second, ParseOptions::default()),
            Err(ParseError::Protected)
        );
        let prefix = compound(&["Root Entry", "EncryptedPackageX"]);
        assert_eq!(error(&prefix), Some(ParseError::LegacyOffice));
    }

    #[test]
    fn a_named_format_skips_the_check() {
        let options = ParseOptions {
            input_format: Some(Format::Docx),
            ..ParseOptions::default()
        };
        let encrypted = compound(&["Root Entry", "EncryptedPackage"]);
        assert_eq!(parse(&encrypted, options), Err(ParseError::InvalidDocx));
    }
}
