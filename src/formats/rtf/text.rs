use encoding_rs::Encoding;

/// How a font's bytes become characters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Font {
    Text(&'static Encoding),
    Symbol,
    Wingdings,
    Wingdings2,
    /// A symbol font whose characters have no known Unicode equivalent.
    Dingbats,
}

const SYMBOL_CHARSET: i32 = 2;

impl Font {
    pub(super) fn new(
        name: &str,
        charset: Option<i32>,
        code_page: Option<i32>,
        default: &'static Encoding,
    ) -> Self {
        let name = name.trim().to_ascii_lowercase();
        match name.as_str() {
            "symbol" => return Self::Symbol,
            "wingdings" => return Self::Wingdings,
            "wingdings 2" => return Self::Wingdings2,
            "wingdings 3" | "webdings" | "zapfdingbats" | "zapf dingbats" => {
                return Self::Dingbats;
            }
            _ => {}
        }
        if charset == Some(SYMBOL_CHARSET) {
            return Self::Dingbats;
        }
        let encoding = match code_page {
            Some(page) => encoding(page),
            None => charset.and_then(charset_encoding),
        };
        Self::Text(encoding.unwrap_or(default))
    }

    pub(super) fn is_text(self) -> bool {
        matches!(self, Self::Text(_))
    }

    pub(super) fn decode(self, bytes: &[u8], out: &mut String) {
        match self {
            Self::Text(encoding) => out.push_str(&encoding.decode_without_bom_handling(bytes).0),
            _ => out.extend(bytes.iter().filter_map(|byte| self.symbol(*byte))),
        }
    }

    /// Maps a private-use character such as `\u-3913`, which Word writes for symbol font glyphs.
    /// A text font maps them as the Symbol font, the usual source of such characters.
    pub(super) fn private_use(self, code: u32) -> Option<char> {
        let font = if self.is_text() { Self::Symbol } else { self };
        code.checked_sub(0xF000)
            .and_then(|code| u8::try_from(code).ok())
            .and_then(|byte| font.symbol(byte))
    }

    fn symbol(self, code: u8) -> Option<char> {
        if code <= b' ' {
            return matches!(code, b' ' | b'\t').then_some(char::from(code));
        }
        let mapped = match (self, code) {
            (Self::Symbol, 0xB7) | (Self::Wingdings, 0x9F) => '•',
            (Self::Symbol, 0xB4) => '×',
            (Self::Symbol, 0xB0) => '°',
            (Self::Symbol, 0xB1) => '±',
            (Self::Symbol, 0xA3) => '≤',
            (Self::Symbol, 0xB3) => '≥',
            (Self::Symbol, 0xB9) => '≠',
            (Self::Symbol, 0xAE) => '→',
            (Self::Symbol, 0xAC) => '←',
            (Self::Symbol, 0xD3 | 0xE3) => '©',
            (Self::Symbol, 0xD2 | 0xE2) => '®',
            (Self::Symbol, 0xD4 | 0xE4) => '™',
            (Self::Symbol, 0x22) => '∀',
            (Self::Symbol, 0x24) => '∃',
            (Self::Symbol, 0x40) => '≅',
            (Self::Symbol, 0x61..=0x7A) => {
                return "αβχδεφγηιϕκλμνοπθρστυϖωξψζ"
                    .chars()
                    .nth(usize::from(code - 0x61));
            }
            (Self::Symbol, 0x41..=0x5A) => {
                return "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ"
                    .chars()
                    .nth(usize::from(code - 0x41));
            }
            (Self::Symbol, 0x21..=0x7E) => char::from(code),
            (Self::Wingdings, 0xFC) | (Self::Wingdings2, 0x50) => '✓',
            (Self::Wingdings, 0xFB) | (Self::Wingdings2, 0x4F) => '✗',
            (Self::Wingdings, 0xFE) | (Self::Wingdings2, 0x52) => '☑',
            (Self::Wingdings, 0xFD) | (Self::Wingdings2, 0x54) => '☒',
            (Self::Wingdings, 0x6F | 0xA8) | (Self::Wingdings2, 0xA3) => '☐',
            (Self::Wingdings, 0x71) => '❑',
            (Self::Wingdings, 0x6E) => '■',
            (Self::Wingdings, 0xA7) => '▪',
            (Self::Wingdings, 0x76) => '❖',
            (Self::Wingdings, 0xD8) => '➢',
            (Self::Wingdings, 0xE0 | 0xE8) => '➔',
            _ => return None,
        };
        Some(mapped)
    }
}

/// The decoder for an RTF `\fcharset`. ANSI and default charsets return `None` and use the
/// document's code page.
fn charset_encoding(charset: i32) -> Option<&'static Encoding> {
    use encoding_rs::{
        BIG5, EUC_KR, GBK, MACINTOSH, SHIFT_JIS, WINDOWS_874, WINDOWS_1250, WINDOWS_1251,
        WINDOWS_1253, WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258,
        X_MAC_CYRILLIC,
    };
    Some(match charset {
        77 => MACINTOSH,
        78 | 128 => SHIFT_JIS,
        79 | 129 => EUC_KR,
        80 | 134 => GBK,
        81 | 136 => BIG5,
        89 => X_MAC_CYRILLIC,
        161 => WINDOWS_1253,
        162 => WINDOWS_1254,
        163 => WINDOWS_1258,
        177 => WINDOWS_1255,
        178 => WINDOWS_1256,
        186 => WINDOWS_1257,
        204 => WINDOWS_1251,
        222 => WINDOWS_874,
        238 => WINDOWS_1250,
        _ => return None,
    })
}

/// The decoder for a Windows code page. DOS code pages fall back to Windows Latin 1,
/// which shares their ASCII range.
pub(super) fn encoding(page: i32) -> Option<&'static Encoding> {
    use encoding_rs::{
        BIG5, EUC_KR, GBK, IBM866, ISO_8859_2, ISO_8859_3, ISO_8859_4, ISO_8859_5, ISO_8859_6,
        ISO_8859_7, ISO_8859_8, ISO_8859_10, ISO_8859_13, ISO_8859_14, ISO_8859_15, KOI8_R, KOI8_U,
        MACINTOSH, SHIFT_JIS, UTF_8, WINDOWS_874, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252,
        WINDOWS_1253, WINDOWS_1254, WINDOWS_1255, WINDOWS_1256, WINDOWS_1257, WINDOWS_1258,
        X_MAC_CYRILLIC,
    };
    Some(match page {
        437 | 850 | 1252 | 20127 | 28591 => WINDOWS_1252,
        866 => IBM866,
        874 => WINDOWS_874,
        932 | 10001 => SHIFT_JIS,
        936 | 10008 | 54936 => GBK,
        949 | 10003 => EUC_KR,
        950 | 10002 => BIG5,
        1250 => WINDOWS_1250,
        1251 => WINDOWS_1251,
        1253 => WINDOWS_1253,
        1254 => WINDOWS_1254,
        1255 => WINDOWS_1255,
        1256 => WINDOWS_1256,
        1257 => WINDOWS_1257,
        1258 => WINDOWS_1258,
        10000 => MACINTOSH,
        10007 | 10017 => X_MAC_CYRILLIC,
        20866 => KOI8_R,
        21866 => KOI8_U,
        28592 => ISO_8859_2,
        28593 => ISO_8859_3,
        28594 => ISO_8859_4,
        28595 => ISO_8859_5,
        28596 => ISO_8859_6,
        28597 => ISO_8859_7,
        28598 => ISO_8859_8,
        28600 => ISO_8859_10,
        28603 => ISO_8859_13,
        28604 => ISO_8859_14,
        28605 => ISO_8859_15,
        65001 => UTF_8,
        _ => return None,
    })
}
