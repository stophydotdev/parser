/// An automatic numbering scheme such as `arabicPeriod` or `alphaLcParenR`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Scheme {
    digits: Digits,
    wrap: Wrap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Digits {
    Arabic,
    AlphaLower,
    AlphaUpper,
    RomanLower,
    RomanUpper,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Wrap {
    Period,
    Parenthesis,
    Parentheses,
}

impl Scheme {
    pub(super) fn parse(kind: &str) -> Self {
        let digits = match kind.get(..7) {
            Some("alphaLc") => Digits::AlphaLower,
            Some("alphaUc") => Digits::AlphaUpper,
            Some("romanLc") => Digits::RomanLower,
            Some("romanUc") => Digits::RomanUpper,
            _ => Digits::Arabic,
        };
        let wrap = if kind.ends_with("ParenBoth") {
            Wrap::Parentheses
        } else if kind.ends_with("ParenR") {
            Wrap::Parenthesis
        } else {
            Wrap::Period
        };
        Self { digits, wrap }
    }

    /// The marker of the `number`th item, such as `3.`, `c)` or `(iv)`.
    pub(super) fn label(self, number: u32) -> String {
        let number = number.max(1);
        let digits = match self.digits {
            Digits::Arabic => number.to_string(),
            Digits::AlphaLower | Digits::AlphaUpper => {
                let base = if self.digits == Digits::AlphaLower {
                    b'a'
                } else {
                    b'A'
                };
                let letter = char::from(base + ((number - 1) % 26) as u8);
                std::iter::repeat_n(letter, ((number - 1) / 26 + 1) as usize).collect()
            }
            Digits::RomanLower => roman(number).to_lowercase(),
            Digits::RomanUpper => roman(number),
        };
        match self.wrap {
            Wrap::Period => format!("{digits}."),
            Wrap::Parenthesis => format!("{digits})"),
            Wrap::Parentheses => format!("({digits})"),
        }
    }
}

fn roman(mut number: u32) -> String {
    const NUMERALS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut text = String::new();
    for (value, numeral) in NUMERALS {
        while number >= value {
            text.push_str(numeral);
            number -= value;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::Scheme;

    #[test]
    fn labels_numbers_in_their_scheme() {
        let label = |kind: &str, number: u32| Scheme::parse(kind).label(number);
        assert_eq!(label("arabicPeriod", 12), "12.");
        assert_eq!(label("arabicParenBoth", 3), "(3)");
        assert_eq!(label("alphaLcParenR", 2), "b)");
        assert_eq!(label("alphaUcPeriod", 28), "BB.");
        assert_eq!(label("romanLcPeriod", 14), "xiv.");
        assert_eq!(label("romanUcParenR", 1999), "MCMXCIX)");
    }
}
