/// One token of an RTF stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Token<'a> {
    Open,
    Close,
    /// A control word and its numeric parameter, such as `\fs24`.
    Word(&'a [u8], Option<i32>),
    /// A control symbol, such as `\~` or `\*`.
    Symbol(u8),
    /// A byte written as `\'hh`.
    Hex(u8),
    /// Literal bytes, without line breaks.
    Text(&'a [u8]),
}

/// Control words are at most 32 letters long.
const MAX_WORD: usize = 32;
const MAX_DIGITS: usize = 10;

#[derive(Default)]
pub(super) struct Lexer<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Lexer<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub(super) fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.bytes.get(self.position..)?;
            let &byte = rest.first()?;
            match byte {
                b'{' => {
                    self.position += 1;
                    return Some(Token::Open);
                }
                b'}' => {
                    self.position += 1;
                    return Some(Token::Close);
                }
                b'\\' => {
                    if let Some(token) = self.control() {
                        return Some(token);
                    }
                }
                b'\r' | b'\n' => self.position += 1,
                _ => {
                    let length = rest
                        .iter()
                        .position(|byte| matches!(byte, b'{' | b'}' | b'\\' | b'\r' | b'\n'))
                        .unwrap_or(rest.len());
                    self.position += length;
                    return Some(Token::Text(&rest[..length]));
                }
            }
        }
    }

    /// Reads the control sequence at the cursor. Binary data after `\binN` is skipped.
    fn control(&mut self) -> Option<Token<'a>> {
        let start = self.position + 1;
        let Some(&first) = self.bytes.get(start) else {
            self.position = start;
            return None;
        };
        if !first.is_ascii_alphabetic() {
            self.position = start + 1;
            return match first {
                b'\'' => self.hex(),
                b'\r' | b'\n' => Some(Token::Word(b"par", None)),
                _ => Some(Token::Symbol(first)),
            };
        }
        let letters = self.run(start, u8::is_ascii_alphabetic);
        let name = &self.bytes[start..start + letters.min(MAX_WORD)];
        let mut cursor = start + letters;
        let negative = self.bytes.get(cursor) == Some(&b'-')
            && self.bytes.get(cursor + 1).is_some_and(u8::is_ascii_digit);
        cursor += usize::from(negative);
        let digits = self.run(cursor, u8::is_ascii_digit);
        let parameter = (digits > 0).then(|| {
            let value = self.bytes[cursor..cursor + digits.min(MAX_DIGITS)]
                .iter()
                .fold(0_i64, |value, digit| value * 10 + i64::from(digit - b'0'));
            let value = if negative { -value } else { value };
            i32::try_from(value).unwrap_or(if negative { i32::MIN } else { i32::MAX })
        });
        cursor += digits;
        if self.bytes.get(cursor) == Some(&b' ') {
            cursor += 1;
        }
        self.position = cursor;
        if name == b"bin" {
            let length = parameter.and_then(|length| usize::try_from(length).ok());
            self.position = (cursor + length.unwrap_or(0)).min(self.bytes.len());
            return None;
        }
        Some(Token::Word(name, parameter))
    }

    fn hex(&mut self) -> Option<Token<'a>> {
        let digit = |offset: usize| {
            self.bytes
                .get(self.position + offset)
                .and_then(|byte| char::from(*byte).to_digit(16))
        };
        let (Some(high), Some(low)) = (digit(0), digit(1)) else {
            return None;
        };
        self.position += 2;
        u8::try_from(high * 16 + low).ok().map(Token::Hex)
    }

    fn run(&self, start: usize, accept: impl Fn(&u8) -> bool) -> usize {
        self.bytes.get(start..).map_or(0, |rest| {
            rest.iter().take_while(|byte| accept(byte)).count()
        })
    }

    /// Skips the rest of the group just opened, through its closing brace.
    pub(super) fn skip_group(&mut self) {
        let mut depth = 1_usize;
        while let Some(rest) = self.bytes.get(self.position..) {
            let Some(offset) = memchr::memchr3(b'{', b'}', b'\\', rest) else {
                break;
            };
            self.position += offset;
            match rest[offset] {
                b'{' => {
                    depth += 1;
                    self.position += 1;
                }
                b'}' => {
                    depth -= 1;
                    self.position += 1;
                    if depth == 0 {
                        return;
                    }
                }
                _ if rest[offset + 1..].starts_with(b"bin") => drop(self.control()),
                _ => self.position += 2,
            }
        }
        self.position = self.bytes.len();
    }
}

#[cfg(test)]
mod tests {
    use super::{Lexer, Token};

    fn tokens(input: &[u8]) -> Vec<Token<'_>> {
        let mut lexer = Lexer::new(input);
        std::iter::from_fn(|| lexer.next()).collect()
    }

    #[test]
    fn reads_words_parameters_symbols_and_hex() {
        assert_eq!(
            tokens(b"{\\fs24 a\\u-3913 b\\'e9\\~\\\r\n}"),
            [
                Token::Open,
                Token::Word(b"fs", Some(24)),
                Token::Text(b"a"),
                Token::Word(b"u", Some(-3913)),
                Token::Text(b"b"),
                Token::Hex(0xE9),
                Token::Symbol(b'~'),
                Token::Word(b"par", None),
                Token::Close,
            ]
        );
    }

    #[test]
    fn skips_binary_data_and_nested_groups() {
        let mut lexer = Lexer::new(b"{\\pict\\bin3 }{}{a\\}}}x");
        assert_eq!(lexer.next(), Some(Token::Open));
        assert_eq!(lexer.next(), Some(Token::Word(b"pict", None)));
        lexer.skip_group();
        assert_eq!(lexer.next(), Some(Token::Text(b"x")));
        assert_eq!(
            tokens(b"\\bin99999999999 x"),
            Vec::<Token<'_>>::new(),
            "binary length past the end stops at the end"
        );
    }
}
