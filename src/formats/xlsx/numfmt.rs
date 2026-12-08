use std::fmt::Write;
use std::iter::Peekable;
use std::str::Chars;

/// A parsed Excel number format code, such as `#,##0.00` or `m/d/yyyy`.
#[derive(Debug)]
pub(super) struct NumberFormat {
    sections: Vec<Section>,
}

#[derive(Debug)]
struct Section {
    tokens: Vec<Token>,
    condition: Option<(Comparison, f64)>,
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    Number(Layout),
    Date,
    Text,
}

#[derive(Clone, Copy, Debug)]
enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

#[derive(Debug, PartialEq)]
enum Token {
    Literal(String),
    Digit(u8),
    Point,
    Comma,
    Percent,
    Exponent { plus: bool },
    Slash,
    Text,
    General,
    Date(Part),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Year(usize),
    Month(usize),
    MonthOrMinute(usize),
    Minute(usize),
    Day(usize),
    Hour(usize),
    Second(usize),
    TotalHours(usize),
    TotalMinutes(usize),
    TotalSeconds(usize),
    Meridiem { short: bool, lower: bool },
}

/// Where the digit placeholders of a number section go.
#[derive(Debug, Default)]
struct Layout {
    integer: Vec<u8>,
    decimals: Vec<u8>,
    exponent: Option<usize>,
    grouping: bool,
    scale: i32,
    percent: i32,
    fraction: bool,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

impl NumberFormat {
    pub(super) const GENERAL: Self = Self {
        sections: Vec::new(),
    };

    /// Parses a format code; codes Excel would reject for length fall back to General.
    pub(super) fn parse(code: &str) -> Self {
        if code.len() > 255 || code.eq_ignore_ascii_case("general") {
            return Self::GENERAL;
        }
        let mut sections = Vec::new();
        let mut tokens = Vec::new();
        let mut condition = None;
        let mut chars = code.chars().peekable();
        while let Some(char) = chars.next() {
            match char {
                ';' => sections.push(Section::new(std::mem::take(&mut tokens), condition.take())),
                '"' => tokens.push(Token::Literal(
                    chars.by_ref().take_while(|&c| c != '"').collect(),
                )),
                '\\' => {
                    if let Some(next) = chars.next() {
                        literal(&mut tokens, next);
                    }
                }
                '_' | '*' => {
                    chars.next();
                }
                '[' => {
                    let inner: String = chars.by_ref().take_while(|&c| c != ']').collect();
                    match bracket(&inner) {
                        Bracket::Token(token) => tokens.push(token),
                        Bracket::Condition(parsed) => condition = Some(parsed),
                        Bracket::Ignored => {}
                    }
                }
                '0' | '#' | '?' => tokens.push(Token::Digit(char as u8)),
                '.' => tokens.push(Token::Point),
                ',' => tokens.push(Token::Comma),
                '%' => tokens.push(Token::Percent),
                '/' => tokens.push(Token::Slash),
                '@' => tokens.push(Token::Text),
                'E' | 'e' if matches!(chars.peek(), Some('+' | '-')) => {
                    let plus = chars.next() == Some('+');
                    tokens.push(Token::Exponent { plus });
                }
                'G' | 'g' if skip_ignoring_case(&mut chars, "eneral") => {
                    tokens.push(Token::General);
                }
                'A' | 'a' if skip_ignoring_case(&mut chars, "m/pm") => {
                    let lower = char == 'a';
                    tokens.push(Token::Date(Part::Meridiem {
                        short: false,
                        lower,
                    }));
                }
                'A' | 'a' if skip_ignoring_case(&mut chars, "/p") => {
                    let lower = char == 'a';
                    tokens.push(Token::Date(Part::Meridiem { short: true, lower }));
                }
                'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                    let mut count = 1;
                    while chars.next_if(|c| c.eq_ignore_ascii_case(&char)).is_some() {
                        count += 1;
                    }
                    tokens.push(Token::Date(match char.to_ascii_lowercase() {
                        'y' => Part::Year(count),
                        'm' => Part::MonthOrMinute(count),
                        'd' => Part::Day(count),
                        'h' => Part::Hour(count),
                        _ => Part::Second(count),
                    }));
                }
                _ => literal(&mut tokens, char),
            }
        }
        sections.push(Section::new(tokens, condition));
        Self { sections }
    }

    /// Whether this format shows dates or times.
    pub(super) fn is_date(&self) -> bool {
        self.sections
            .first()
            .is_some_and(|section| matches!(section.kind, Kind::Date))
    }

    /// Renders a number as Excel displays it with this format.
    pub(super) fn format(&self, value: f64, date1904: bool) -> String {
        let Some((section, shown)) = self.section(value).filter(|_| value.is_finite()) else {
            return general(value);
        };
        let text = match &section.kind {
            Kind::Number(layout) => number(&section.tokens, layout, shown),
            Kind::Date => match date(&section.tokens, shown, date1904) {
                Some(text) => text,
                None => return general(value),
            },
            Kind::Text => return general(value),
        };
        match text.trim() {
            trimmed if trimmed.len() == text.len() => text,
            trimmed => trimmed.to_owned(),
        }
    }

    /// Picks the section for a value and the value it shows: negative and zero sections show
    /// the magnitude, since their sign is part of the format.
    fn section(&self, value: f64) -> Option<(&Section, f64)> {
        let mut numeric = self
            .sections
            .iter()
            .filter(|section| !matches!(section.kind, Kind::Text))
            .take(3);
        if self
            .sections
            .iter()
            .any(|section| section.condition.is_some())
        {
            return numeric
                .find(|section| {
                    section
                        .condition
                        .is_none_or(|(comparison, limit)| comparison.holds(value, limit))
                })
                .map(|section| (section, value));
        }
        let positive = numeric.next()?;
        let negative = numeric.next();
        let zero = numeric.next();
        Some(match (negative, zero) {
            (Some(negative), _) if value < 0.0 => (negative, -value),
            (_, Some(zero)) if value == 0.0 => (zero, value),
            _ => (positive, value),
        })
    }
}

impl Section {
    fn new(mut tokens: Vec<Token>, condition: Option<(Comparison, f64)>) -> Self {
        let kind = if tokens.iter().any(|token| matches!(token, Token::Date(_))) {
            resolve_minutes(&mut tokens);
            Kind::Date
        } else if tokens.contains(&Token::Text) {
            Kind::Text
        } else {
            Kind::Number(Layout::new(&tokens))
        };
        Self {
            tokens,
            condition,
            kind,
        }
    }
}

impl Comparison {
    fn holds(self, value: f64, limit: f64) -> bool {
        match self {
            Self::Less => value < limit,
            Self::LessOrEqual => value <= limit,
            Self::Greater => value > limit,
            Self::GreaterOrEqual => value >= limit,
            Self::Equal => value == limit,
            Self::NotEqual => value != limit,
        }
    }
}

impl Layout {
    fn new(tokens: &[Token]) -> Self {
        let mut layout = Self::default();
        let mut after_point = false;
        let mut commas = 0;
        for token in tokens {
            match token {
                Token::Digit(kind) => {
                    if let Some(digits) = &mut layout.exponent {
                        *digits += 1;
                    } else if after_point {
                        layout.decimals.push(*kind);
                    } else {
                        layout.grouping |= commas > 0 && !layout.integer.is_empty();
                        layout.integer.push(*kind);
                    }
                    commas = 0;
                }
                Token::Comma => commas += 1,
                Token::Point if !after_point && layout.exponent.is_none() => {
                    after_point = true;
                    layout.scale += std::mem::take(&mut commas);
                }
                Token::Exponent { .. } => {
                    layout.scale += std::mem::take(&mut commas);
                    layout.exponent = Some(0);
                }
                Token::Percent => layout.percent += 1,
                Token::Slash => layout.fraction = true,
                _ => {}
            }
        }
        layout.scale += commas;
        layout
    }
}

fn literal(tokens: &mut Vec<Token>, char: char) {
    match tokens.last_mut() {
        Some(Token::Literal(text)) => text.push(char),
        _ => tokens.push(Token::Literal(char.into())),
    }
}

fn skip_ignoring_case(chars: &mut Peekable<Chars<'_>>, text: &str) -> bool {
    let mut ahead = chars.clone();
    let matched = text.chars().all(|expected| {
        ahead
            .next()
            .is_some_and(|c| c.eq_ignore_ascii_case(&expected))
    });
    if matched {
        *chars = ahead;
    }
    matched
}

enum Bracket {
    Token(Token),
    Condition((Comparison, f64)),
    Ignored,
}

fn bracket(inner: &str) -> Bracket {
    if let Some(currency) = inner.strip_prefix('$') {
        let symbol = currency.split('-').next().unwrap_or_default();
        return match symbol {
            "" => Bracket::Ignored,
            symbol => Bracket::Token(Token::Literal(symbol.to_owned())),
        };
    }
    let mut letters = inner.chars();
    if let Some(first) = letters.next().map(|c| c.to_ascii_lowercase())
        && letters.all(|c| c.eq_ignore_ascii_case(&first))
    {
        let count = inner.len();
        match first {
            'h' => return Bracket::Token(Token::Date(Part::TotalHours(count))),
            'm' => return Bracket::Token(Token::Date(Part::TotalMinutes(count))),
            's' => return Bracket::Token(Token::Date(Part::TotalSeconds(count))),
            _ => {}
        }
    }
    let comparisons = [
        ("<=", Comparison::LessOrEqual),
        (">=", Comparison::GreaterOrEqual),
        ("<>", Comparison::NotEqual),
        ("<", Comparison::Less),
        (">", Comparison::Greater),
        ("=", Comparison::Equal),
    ];
    comparisons
        .into_iter()
        .find_map(|(prefix, comparison)| {
            let limit = inner.strip_prefix(prefix)?.trim().parse().ok()?;
            Some(Bracket::Condition((comparison, limit)))
        })
        .unwrap_or(Bracket::Ignored)
}

/// An `m` or `mm` means minutes right after hours or right before seconds.
fn resolve_minutes(tokens: &mut [Token]) {
    let parts: Vec<(usize, Part)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| match token {
            Token::Date(part) => Some((index, *part)),
            _ => None,
        })
        .collect();
    for (position, &(index, part)) in parts.iter().enumerate() {
        let Part::MonthOrMinute(count) = part else {
            continue;
        };
        let after_hour = position.checked_sub(1).is_some_and(|previous| {
            matches!(parts[previous].1, Part::Hour(_) | Part::TotalHours(_))
        });
        let before_second = parts
            .get(position + 1)
            .is_some_and(|(_, next)| matches!(next, Part::Second(_) | Part::TotalSeconds(_)));
        tokens[index] = Token::Date(if count <= 2 && (after_hour || before_second) {
            Part::Minute(count)
        } else {
            Part::Month(count)
        });
    }
}

/// Excel's General format: up to 15 significant digits, scientific for extreme magnitudes.
pub(super) fn general(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    if (1e-9..1e15).contains(&value.abs()) {
        let shortest = value.to_string();
        let significant = shortest
            .bytes()
            .filter(u8::is_ascii_digit)
            .skip_while(|&digit| digit == b'0')
            .count();
        if significant <= 15 {
            return shortest;
        }
    }
    let (digits, exponent) = significant(value.abs());
    let sign = if value < 0.0 { "-" } else { "" };
    if !(-10..15).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        let exponent = exponent.abs();
        return format!("{sign}{first}{point}{rest}E{exponent_sign}{exponent:02}");
    }
    if exponent < 0 {
        let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
        return format!("{sign}0.{zeros}{digits}");
    }
    let (integer, fraction) = digits.split_at(digits.len().min(exponent as usize + 1));
    let zeros = "0".repeat(exponent as usize + 1 - integer.len());
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{integer}{zeros}{point}{fraction}")
}

/// A positive value's 15 significant digits without trailing zeros, and the power of ten of
/// the first digit. Excel stores and shows 15 digits, so this drops binary noise like
/// 0.30000000000000004.
fn significant(value: f64) -> (String, i32) {
    let text = format!("{value:.14e}");
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mut digits = mantissa.replace('.', "");
    digits.truncate(digits.trim_end_matches('0').len().max(1));
    (digits, exponent.parse().unwrap_or(0))
}

/// Rounds a non-negative value half away from zero to `decimals` places. Returns the integer
/// digits without leading zeros and exactly `decimals` fraction digits. Integer arithmetic
/// suffices unless the value sits near a rounding tie, where Excel's 15-digit precision decides.
fn fixed(value: f64, decimals: usize) -> (String, String) {
    let scaled = value * 10f64.powi(decimals as i32);
    let fraction = scaled - scaled.floor();
    if decimals <= 15 && scaled < 1e15 && (fraction - 0.5).abs() > scaled * 1e-14 + 1e-9 {
        let rounded = scaled.round() as u64;
        let unit = 10u64.pow(decimals as u32);
        let integer = match rounded / unit {
            0 => String::new(),
            integer => integer.to_string(),
        };
        return (integer, format!("{:0decimals$}", rounded % unit));
    }
    let (digits, exponent) = significant(value);
    let kept = usize::try_from(exponent + 1 + decimals as i32).unwrap_or(0);
    let mut rounded: Vec<u8> = digits
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(kept)
        .collect();
    if exponent + 1 + decimals as i32 >= 0 && digits.as_bytes().get(kept) >= Some(&b'5') {
        round_up(&mut rounded);
    }
    if rounded.len() < decimals {
        rounded.splice(0..0, std::iter::repeat_n(b'0', decimals - rounded.len()));
    }
    let (integer, fraction) = rounded.split_at(rounded.len() - decimals);
    let integer = integer.iter().skip_while(|&&digit| digit == b'0');
    (
        integer.map(|&digit| char::from(digit)).collect(),
        fraction.iter().map(|&digit| char::from(digit)).collect(),
    )
}

fn round_up(digits: &mut Vec<u8>) {
    for digit in digits.iter_mut().rev() {
        if *digit == b'9' {
            *digit = b'0';
        } else {
            *digit += 1;
            return;
        }
    }
    digits.insert(0, b'1');
}

fn number(tokens: &[Token], layout: &Layout, value: f64) -> String {
    let magnitude = value.abs() * 100f64.powi(layout.percent) / 1000f64.powi(layout.scale);
    if layout.fraction && !layout.integer.is_empty() {
        return signed(value, fraction(tokens, magnitude));
    }
    let (integer, decimals, exponent) = if let Some(digits) = layout.exponent {
        scientific(layout, magnitude, digits)
    } else {
        let (integer, decimals) = fixed(magnitude, layout.decimals.len());
        (integer, decimals, None)
    };
    let shown = shown_decimals(&layout.decimals, &decimals);
    let (mut integer_slot, mut decimal_slot) = (0, 0);
    let mut output = String::with_capacity(16);
    let mut zone = Zone::Integer;
    for token in tokens {
        match (token, zone) {
            (Token::Literal(text), _) => output.push_str(text),
            (Token::Digit(_), Zone::Integer) => {
                if !layout.grouping {
                    push_integer_slot(&mut output, &layout.integer, &integer, integer_slot);
                } else if integer_slot == 0 {
                    let mut padded = String::new();
                    for slot in 0..layout.integer.len() {
                        push_integer_slot(&mut padded, &layout.integer, &integer, slot);
                    }
                    push_grouped(&mut output, &padded);
                }
                integer_slot += 1;
            }
            (Token::Digit(_), Zone::Decimals) => {
                match layout.decimals.get(decimal_slot) {
                    Some(_) if decimal_slot < shown => {
                        output.push_str(&decimals[decimal_slot..=decimal_slot]);
                    }
                    Some(b'?') => output.push(' '),
                    _ => {}
                }
                decimal_slot += 1;
            }
            (Token::Digit(_), Zone::Exponent) => {
                if let Some((_, digits)) = &exponent {
                    output.push_str(digits);
                }
                zone = Zone::Done;
            }
            (Token::Point, Zone::Integer) => {
                if layout.integer.is_empty() {
                    output.push_str(&integer);
                }
                output.push('.');
                zone = Zone::Decimals;
            }
            (Token::Exponent { plus }, Zone::Integer | Zone::Decimals) => {
                output.push('E');
                match &exponent {
                    Some((true, _)) => output.push('-'),
                    _ if *plus => output.push('+'),
                    _ => {}
                }
                zone = Zone::Exponent;
            }
            (Token::Percent, _) => output.push('%'),
            (Token::Slash, _) => output.push('/'),
            (Token::General, _) => output.push_str(&general(magnitude)),
            _ => {}
        }
    }
    signed(value, output)
}

#[derive(Clone, Copy)]
enum Zone {
    Integer,
    Decimals,
    Exponent,
    Done,
}

fn signed(value: f64, mut output: String) -> String {
    if value < 0.0
        && output
            .bytes()
            .any(|byte| byte.is_ascii_digit() && byte != b'0')
    {
        output.insert(0, '-');
    }
    output
}

/// Mantissa digits and the exponent (negative flag and zero-padded digits) for `0.00E+00`.
fn scientific(
    layout: &Layout,
    magnitude: f64,
    exponent_digits: usize,
) -> (String, String, Option<(bool, String)>) {
    let width = layout.integer.len().max(1) as i32;
    let engineering = width > 1 && layout.integer.first() == Some(&b'#');
    let step = if engineering { width } else { 1 };
    let mut power = match magnitude {
        0.0 => 0,
        _ if engineering => significant(magnitude).1.div_euclid(width) * width,
        _ => significant(magnitude).1 - (width - 1),
    };
    let (mut integer, mut decimals) = fixed(magnitude / 10f64.powi(power), layout.decimals.len());
    if integer.len() as i32 > width {
        power += step;
        (integer, decimals) = fixed(magnitude / 10f64.powi(power), layout.decimals.len());
    }
    let digits = format!("{:0exponent_digits$}", power.unsigned_abs());
    (integer, decimals, Some((power < 0, digits)))
}

/// Pushes one integer placeholder: digits fill placeholders from the right and the leftmost
/// placeholder also takes any extra digits.
fn push_integer_slot(output: &mut String, placeholders: &[u8], digits: &str, slot: usize) {
    let count = placeholders.len();
    if slot == 0 && digits.len() > count {
        output.push_str(&digits[..digits.len() - count]);
    }
    match (digits.len() + slot).checked_sub(count) {
        Some(position) => output.push_str(&digits[position..=position]),
        None if placeholders[slot] == b'0' => output.push('0'),
        None if placeholders[slot] == b'?' => output.push(' '),
        None => {}
    }
}

fn push_grouped(output: &mut String, text: &str) {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let mut seen = 0;
    for char in text.chars() {
        output.push(char);
        if char.is_ascii_digit() {
            seen += 1;
            if seen < digits && (digits - seen) % 3 == 0 {
                output.push(',');
            }
        }
    }
}

/// How many decimals show: trailing zeros vanish under `#` and become spaces under `?`.
fn shown_decimals(placeholders: &[u8], digits: &str) -> usize {
    let mut shown = placeholders.len();
    while shown > 0 && placeholders[shown - 1] != b'0' && digits.as_bytes()[shown - 1] == b'0' {
        shown -= 1;
    }
    shown
}

/// Renders `# ?/?`-style fractions, with a fixed denominator for codes like `# ?/8`.
fn fraction(tokens: &[Token], magnitude: f64) -> String {
    let slash = tokens
        .iter()
        .position(|token| *token == Token::Slash)
        .unwrap_or(tokens.len());
    let (before, after) = tokens.split_at(slash);
    let after = after.get(1..).unwrap_or_default();
    let numerator = before
        .iter()
        .rposition(|token| !matches!(token, Token::Digit(_)))
        .map_or(0, |index| index + 1);
    let has_whole = before[..numerator]
        .iter()
        .any(|token| matches!(token, Token::Digit(_)));
    let denominator_digits = after
        .iter()
        .take_while(|token| matches!(token, Token::Digit(_)))
        .count();
    let fixed_denominator = match after.first() {
        Some(Token::Literal(text)) => text.trim().parse::<u64>().ok().filter(|&d| d > 0),
        _ => None,
    };
    let whole = if has_whole { magnitude.trunc() } else { 0.0 };
    let max_denominator = 10u64.pow(denominator_digits.clamp(1, 4) as u32) - 1;
    let (numerator, denominator) =
        approximate(magnitude - whole, fixed_denominator, max_denominator);
    let (whole, numerator) = if numerator == denominator && numerator > 0 {
        (whole + 1.0, 0)
    } else {
        (whole, numerator)
    };
    let mut output: String = before
        .iter()
        .take_while(|token| !matches!(token, Token::Digit(_)))
        .filter_map(|token| match token {
            Token::Literal(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if has_whole && (whole != 0.0 || numerator == 0) || !has_whole && numerator == 0 {
        let _ = write!(output, "{whole} ");
    }
    if numerator != 0 {
        let _ = write!(output, "{numerator}/{denominator}");
    }
    output
}

/// The closest fraction with a bounded denominator, from continued-fraction convergents and
/// the last semiconvergent.
fn approximate(value: f64, fixed: Option<u64>, max_denominator: u64) -> (u64, u64) {
    if let Some(denominator) = fixed {
        return ((value * denominator as f64).round() as u64, denominator);
    }
    let (mut previous, mut current) = ((0u64, 1u64), (1u64, 0u64));
    let mut rest = value;
    loop {
        let whole = rest.floor() as u64;
        let next = (
            whole.saturating_mul(current.0).saturating_add(previous.0),
            whole.saturating_mul(current.1).saturating_add(previous.1),
        );
        if next.1 > max_denominator {
            break;
        }
        (previous, current) = (current, next);
        let fraction = rest - rest.floor();
        if fraction < 1e-9 {
            break;
        }
        rest = 1.0 / fraction;
    }
    let steps = (max_denominator - previous.1) / current.1.max(1);
    let semiconvergent = (
        steps.saturating_mul(current.0).saturating_add(previous.0),
        steps.saturating_mul(current.1).saturating_add(previous.1),
    );
    let error = |(numerator, denominator): (u64, u64)| {
        (value - numerator as f64 / denominator as f64).abs()
    };
    if error(semiconvergent) < error(current) {
        semiconvergent
    } else {
        current
    }
}

fn date(tokens: &[Token], serial: f64, date1904: bool) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let subsecond_digits = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| **token == Token::Point)
        .map(|(index, _)| {
            tokens[index + 1..]
                .iter()
                .take_while(|token| matches!(token, Token::Digit(_)))
                .count()
        })
        .max()
        .unwrap_or(0)
        .min(3);
    let unit = 10i64.pow(subsecond_digits as u32);
    let ticks = (serial * 86_400.0 * unit as f64).round() as i64;
    let time = Time {
        total_seconds: ticks / unit,
        subsecond: ticks % unit,
        twelve_hour: tokens
            .iter()
            .any(|token| matches!(token, Token::Date(Part::Meridiem { .. }))),
        date1904,
    };
    let mut output = String::new();
    let mut index = 0;
    while let Some(token) = tokens.get(index) {
        match token {
            Token::Literal(text) => output.push_str(text),
            Token::Slash => output.push('/'),
            Token::Comma => output.push(','),
            Token::Percent => output.push('%'),
            Token::Point => {
                let digits = tokens[index + 1..]
                    .iter()
                    .take_while(|token| matches!(token, Token::Digit(_)))
                    .count();
                output.push('.');
                if digits > 0 {
                    let shown = digits.min(subsecond_digits);
                    let value = time.subsecond / 10i64.pow((subsecond_digits - shown) as u32);
                    let _ = write!(output, "{value:0shown$}");
                    index += digits;
                }
            }
            Token::Date(part) => time.write(&mut output, *part),
            _ => {}
        }
        index += 1;
    }
    Some(output)
}

struct Time {
    total_seconds: i64,
    subsecond: i64,
    twelve_hour: bool,
    date1904: bool,
}

impl Time {
    fn write(&self, output: &mut String, part: Part) {
        let days = self.total_seconds / 86_400;
        let seconds = self.total_seconds % 86_400;
        let hour = seconds / 3600;
        let (year, month, day) = civil(days, self.date1904);
        let month_name = MONTHS[month - 1];
        let weekday = WEEKDAYS[(days + if self.date1904 { 5 } else { 6 }).rem_euclid(7) as usize];
        let _ = match part {
            Part::Year(..=2) => write!(output, "{:02}", year % 100),
            Part::Year(_) => write!(output, "{year}"),
            Part::Month(1) | Part::MonthOrMinute(1) => write!(output, "{month}"),
            Part::Month(2) | Part::MonthOrMinute(2) => write!(output, "{month:02}"),
            Part::Month(3) => write!(output, "{}", &month_name[..3]),
            Part::Month(5) => write!(output, "{}", &month_name[..1]),
            Part::Month(_) | Part::MonthOrMinute(_) => write!(output, "{month_name}"),
            Part::Day(1) => write!(output, "{day}"),
            Part::Day(2) => write!(output, "{day:02}"),
            Part::Day(3) => write!(output, "{}", &weekday[..3]),
            Part::Day(_) => write!(output, "{weekday}"),
            Part::Hour(count) => {
                let hour = if self.twelve_hour {
                    (hour + 11) % 12 + 1
                } else {
                    hour
                };
                write!(output, "{hour:0width$}", width = count.min(2))
            }
            Part::Minute(count) => write!(
                output,
                "{:0width$}",
                seconds / 60 % 60,
                width = count.min(2)
            ),
            Part::Second(count) => write!(output, "{:0width$}", seconds % 60, width = count.min(2)),
            Part::TotalHours(count) => write!(output, "{:0count$}", self.total_seconds / 3600),
            Part::TotalMinutes(count) => write!(output, "{:0count$}", self.total_seconds / 60),
            Part::TotalSeconds(count) => write!(output, "{:0count$}", self.total_seconds),
            Part::Meridiem { short, lower } => {
                let text = match (hour < 12, short) {
                    (true, false) => "AM",
                    (false, false) => "PM",
                    (true, true) => "A",
                    (false, true) => "P",
                };
                match lower {
                    true => write!(output, "{}", text.to_ascii_lowercase()),
                    false => write!(output, "{text}"),
                }
            }
        };
    }
}

/// Converts whole days since the workbook epoch to a calendar date, keeping Excel's
/// fictitious 1900-01-00 and 1900-02-29.
fn civil(days: i64, date1904: bool) -> (i64, usize, i64) {
    if date1904 {
        return from_days(days - 24_107);
    }
    match days {
        0 => (1900, 1, 0),
        60 => (1900, 2, 29),
        1..60 => from_days(days - 25_568),
        _ => from_days(days - 25_569),
    }
}

/// Days since 1970-01-01 to a proleptic Gregorian date.
fn from_days(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month as usize, day)
}

/// The workbook serial number of an ISO 8601 date such as `2024-03-01` or
/// `2024-03-01T12:30:00`.
pub(super) fn serial(iso: &str, date1904: bool) -> Option<f64> {
    let (date, time) = iso.split_once('T').unwrap_or((iso, ""));
    let mut fields = date.splitn(3, '-').map(str::parse::<i64>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) =
        (fields.next(), fields.next(), fields.next())
    else {
        return None;
    };
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let mut seconds = 0.0;
    for (field, scale) in time
        .split(':')
        .filter(|field| !field.is_empty())
        .zip([3600.0, 60.0, 1.0])
    {
        seconds += field.trim_end_matches('Z').parse::<f64>().ok()? * scale;
    }
    let epoch = if date1904 { -24_107 } else { -25_569 };
    Some((days - epoch) as f64 + seconds / 86_400.0)
}

/// The format code Excel uses for a built-in number format id.
pub(super) fn builtin(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "\"$\"#,##0_);(\"$\"#,##0)",
        6 => "\"$\"#,##0_);[Red](\"$\"#,##0)",
        7 => "\"$\"#,##0.00_);(\"$\"#,##0.00)",
        8 => "\"$\"#,##0.00_);[Red](\"$\"#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 | 27..=31 | 34..=36 | 50..=58 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 | 32 => "h:mm",
        21 | 33 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)",
        42 => "_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)",
        44 => "_(\"$\"* #,##0.00_);_(\"$\"* \\(#,##0.00\\);_(\"$\"* \"-\"??_);_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(code: &str, value: f64) -> String {
        NumberFormat::parse(code).format(value, false)
    }

    #[test]
    fn general_drops_binary_noise_and_keeps_fifteen_digits() {
        assert_eq!(show("General", 0.1 + 0.2), "0.3");
        assert_eq!(show("General", 1.0 / 3.0), "0.333333333333333");
        assert_eq!(show("General", 52.286), "52.286");
        assert_eq!(show("General", -1234.5), "-1234.5");
        assert_eq!(show("General", 123_456_789_012.0), "123456789012");
        assert_eq!(show("General", 0.000_012_5), "0.0000125");
        assert_eq!(show("General", 1.5e20), "1.5E+20");
        assert_eq!(show("General", 2.5e-12), "2.5E-12");
    }

    #[test]
    fn fixed_decimals_round_half_away_from_zero_like_excel() {
        assert_eq!(show("0.00", 2.675), "2.68");
        assert_eq!(show("0.00", 1.005), "1.01");
        assert_eq!(show("0", 2.5), "3");
        assert_eq!(show("0", -2.5), "-3");
        assert_eq!(show("0.0", 9.96), "10.0");
        assert_eq!(show("0.000", 0.0004), "0.000");
        assert_eq!(show("0.00", -0.001), "0.00");
        assert_eq!(show(".00", 0.5), ".50");
        assert_eq!(show("#.##", 3.0), "3.");
        assert_eq!(show("0.0#", 1.5), "1.5");
        assert_eq!(show("0.0#", 1.25), "1.25");
    }

    #[test]
    fn thousands_separators_and_scaling() {
        assert_eq!(show("#,##0", 1_234_567.0), "1,234,567");
        assert_eq!(show("#,##0", 999.0), "999");
        assert_eq!(show("#,##0", 0.0), "0");
        assert_eq!(show("#,##0.00", -1234.5), "-1,234.50");
        assert_eq!(show("#,##0,", 1_234_567.0), "1,235");
        assert_eq!(show("0.0,,\"M\"", 12_345_678.0), "12.3M");
        assert_eq!(show("#,###", 0.0), "");
    }

    #[test]
    fn percentages() {
        assert_eq!(show("0%", 0.256), "26%");
        assert_eq!(show("0.00%", 0.123_45), "12.35%");
        assert_eq!(show("0.0%", -0.05), "-5.0%");
    }

    #[test]
    fn currency_and_accounting() {
        assert_eq!(show("\"$\"#,##0.00", 1234.5), "$1,234.50");
        assert_eq!(show("\"$\"#,##0.00", -1234.5), "-$1,234.50");
        assert_eq!(show(builtin(7).unwrap(), -1234.5), "($1,234.50)");
        assert_eq!(show(builtin(8).unwrap(), 1234.5), "$1,234.50");
        assert_eq!(show(builtin(44).unwrap(), 1234.5), "$1,234.50");
        assert_eq!(show(builtin(44).unwrap(), -1234.5), "$(1,234.50)");
        assert_eq!(show(builtin(44).unwrap(), 0.0), "$-");
        assert_eq!(show(builtin(41).unwrap(), 0.0), "-");
        assert_eq!(show("[$€-407] #,##0.00", 5.0), "€ 5.00");
        assert_eq!(show("#,##0.00 [$€-407]", 5.0), "5.00 €");
        assert_eq!(show("[$-409]#,##0", 5.0), "5");
        assert_eq!(show("[Red]0.00;[Blue]-0.00", -2.0), "-2.00");
    }

    #[test]
    fn sections_pick_by_sign_and_condition() {
        assert_eq!(show("0;(0);\"zero\"", -5.0), "(5)");
        assert_eq!(show("0;(0);\"zero\"", 0.0), "zero");
        assert_eq!(show("0;;", -5.0), "");
        assert_eq!(
            show("[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", 2_500_000.0),
            "2.5M"
        );
        assert_eq!(
            show("[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", 2_500.0),
            "2.5K"
        );
        assert_eq!(
            show("[>=1000000]0.0,,\"M\";[>=1000]0.0,\"K\";0", 25.0),
            "25"
        );
        assert_eq!(show("@", 12.5), "12.5");
        assert_eq!(show("0.00;@", 12.5), "12.50");
    }

    #[test]
    fn literals_between_digits() {
        assert_eq!(show("000-00-0000", 123_456_789.0), "123-45-6789");
        assert_eq!(show("00000", 2134.0), "02134");
        assert_eq!(show("0\" units\"", 7.0), "7 units");
        assert_eq!(show("\\$0.00", 7.0), "$7.00");
    }

    #[test]
    fn scientific() {
        assert_eq!(show("0.00E+00", 12_345.0), "1.23E+04");
        assert_eq!(show("0.00E+00", 0.000_123), "1.23E-04");
        assert_eq!(show("0.00E-00", 12_345.0), "1.23E04");
        assert_eq!(show("0.0E+0", 9.96), "1.0E+1");
        assert_eq!(show("##0.0E+0", 12_345.0), "12.3E+3");
        assert_eq!(show("0.00E+00", 0.0), "0.00E+00");
    }

    #[test]
    fn fractions() {
        assert_eq!(show("# ?/?", 1.5), "1 1/2");
        assert_eq!(show("# ?/?", 0.5), "1/2");
        assert_eq!(show("# ?/?", 2.0), "2");
        assert_eq!(show("# ??/??", 2.14159), "2 14/99");
        assert_eq!(show("# ?/8", 0.375), "3/8");
        assert_eq!(show("?/?", 1.5), "3/2");
    }

    #[test]
    fn dates_and_times() {
        assert_eq!(show(builtin(14).unwrap(), 45_292.0), "1/1/2024");
        assert_eq!(show("yyyy-mm-dd", 45_351.0), "2024-02-29");
        assert_eq!(show("d-mmm-yy", 45_292.0), "1-Jan-24");
        assert_eq!(show("mmmm d, yyyy", 45_292.0), "January 1, 2024");
        assert_eq!(show("dddd", 45_292.0), "Monday");
        assert_eq!(show("ddd mmm d", 1.0), "Sun Jan 1");
        assert_eq!(show("mmmmm", 45_292.0), "J");
        assert_eq!(show("yyyy-mm-dd", 60.0), "1900-02-29");
        assert_eq!(show("yyyy-mm-dd", 61.0), "1900-03-01");
        assert_eq!(show("m/d/yyyy", 0.0), "1/0/1900");
        assert_eq!(show("h:mm AM/PM", 0.75), "6:00 PM");
        assert_eq!(show("h:mm am/pm", 0.0), "12:00 am");
        assert_eq!(show("hh:mm:ss", 0.5 + 1.0 / 86_400.0), "12:00:01");
        assert_eq!(show("h:mm", 0.999_999_9), "0:00");
        assert_eq!(show("[h]:mm:ss", 1.5), "36:00:00");
        assert_eq!(show("mm:ss.0", 1.25 / 1440.0), "01:15.0");
        assert_eq!(show("m/d/yyyy h:mm", 45_292.5), "1/1/2024 12:00");
        assert_eq!(show("yyyy-mm-dd", -1.0), "-1");
        assert_eq!(
            NumberFormat::parse("yyyy-mm-dd").format(0.0, true),
            "1904-01-01"
        );
    }

    #[test]
    fn iso_dates_become_serials() {
        assert_eq!(serial("2024-01-01", false), Some(45_292.0));
        assert_eq!(serial("2024-01-01T18:00:00", false), Some(45_292.75));
        assert_eq!(serial("1904-01-02", true), Some(1.0));
        assert_eq!(serial("not a date", false), None);
    }
}
