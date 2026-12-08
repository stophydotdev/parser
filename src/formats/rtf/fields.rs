use super::text::Font;

const MAX_URL: usize = 2048;
const MAX_INSTRUCTION: usize = 4096;
const CHECKBOX: i32 = 1;
/// The `\ffres` value that means a form field shows its default.
const DEFAULT_RESULT: i32 = 25;

/// A field's instruction and form data, such as `HYPERLINK "https://…"` or a checkbox.
#[derive(Debug, Default)]
pub(super) struct Instruction {
    pub(super) text: String,
    kind: i32,
    result: Option<i32>,
    default: i32,
}

impl Instruction {
    pub(super) fn push(&mut self, text: &str) {
        if self.text.len() < MAX_INSTRUCTION {
            self.text.push_str(text);
        }
    }

    /// Records `\fftype`, `\ffres` or `\ffdefres` from the field's form data.
    pub(super) fn form(&mut self, name: &[u8], value: i32) {
        match name {
            b"fftype" => self.kind = value,
            b"ffres" => self.result = Some(value),
            _ => self.default = value,
        }
    }

    /// Whether a checkbox form field is checked, or `None` for other fields.
    pub(super) fn checkbox(&self) -> Option<bool> {
        let named = arguments(&self.text)
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("FORMCHECKBOX"));
        (named || self.kind == CHECKBOX).then_some(match self.result {
            Some(result) if result != DEFAULT_RESULT => result == 1,
            _ => self.default == 1,
        })
    }

    /// Reads the target of a `HYPERLINK` field; links to bookmarks have none.
    pub(super) fn hyperlink(&self) -> Option<String> {
        let mut arguments = arguments(&self.text);
        if !arguments.next()?.eq_ignore_ascii_case("HYPERLINK") {
            return None;
        }
        while let Some(argument) = arguments.next() {
            if let Some(switch) = argument.strip_prefix('\\') {
                if matches!(switch, "l" | "o" | "t" | "m") {
                    arguments.next();
                }
                continue;
            }
            let target = argument.trim().replace("\\\\", "\\");
            return is_safe_url(&target).then_some(target);
        }
        None
    }

    /// Reads the character a `SYMBOL` field shows, such as `SYMBOL 183 \f "Symbol"`.
    pub(super) fn symbol(&self) -> Option<char> {
        let mut arguments = arguments(&self.text);
        if !arguments.next()?.eq_ignore_ascii_case("SYMBOL") {
            return None;
        }
        let code = arguments.next()?;
        let code = match code.strip_prefix("0x").or_else(|| code.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => code.parse().ok()?,
        };
        let mut font = "Symbol";
        let mut unicode = false;
        while let Some(argument) = arguments.next() {
            match argument {
                "\\f" => font = arguments.next().unwrap_or(font),
                "\\u" => unicode = true,
                _ => {}
            }
        }
        if unicode {
            return char::from_u32(code).filter(|ch| !ch.is_control());
        }
        let font = Font::new(font, None, None, encoding_rs::WINDOWS_1252);
        if (0xF000..=0xF0FF).contains(&code) {
            return font.private_use(code);
        }
        let mut text = String::new();
        font.decode(&[u8::try_from(code).ok()?], &mut text);
        text.chars().next().filter(|ch| !ch.is_control())
    }
}

/// Splits a field instruction into arguments, keeping quoted text together.
fn arguments(instruction: &str) -> impl Iterator<Item = &str> {
    let mut rest = instruction;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let (argument, remainder) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        rest = remainder;
        Some(argument)
    })
}

pub(in crate::formats) fn is_safe_url(url: &str) -> bool {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    !url.is_empty()
        && url.len() <= MAX_URL
        && !matches!(scheme.as_deref(), Some("javascript" | "vbscript" | "data"))
}

#[cfg(test)]
mod tests {
    use super::Instruction;

    fn instruction(text: &str) -> Instruction {
        let mut instruction = Instruction::default();
        instruction.push(text);
        instruction
    }

    #[test]
    fn reads_hyperlink_targets_but_not_bookmarks() {
        assert_eq!(
            instruction(r#" HYPERLINK "https://www.uscourts.gov/forms" \o "Forms" "#).hyperlink(),
            Some("https://www.uscourts.gov/forms".to_owned())
        );
        assert_eq!(instruction(r#"HYPERLINK \l "_Toc1""#).hyperlink(), None);
        assert_eq!(
            instruction("HYPERLINK javascript:alert(1)").hyperlink(),
            None
        );
        assert_eq!(instruction("PAGEREF _Toc1 \\h").hyperlink(), None);
    }

    #[test]
    fn reads_symbols_and_checkboxes() {
        assert_eq!(
            instruction(r#"SYMBOL 183 \f "Symbol" \s 10"#).symbol(),
            Some('•')
        );
        assert_eq!(
            instruction(r#"SYMBOL 0xF0FE \f "Wingdings""#).symbol(),
            Some('☑')
        );
        assert_eq!(
            instruction(r#"SYMBOL 169 \f "Times New Roman""#).symbol(),
            Some('©')
        );
        let mut checked = instruction(" FORMCHECKBOX ");
        assert_eq!(checked.checkbox(), Some(false));
        checked.form(b"ffres", 25);
        checked.form(b"ffdefres", 1);
        assert_eq!(checked.checkbox(), Some(true));
        assert_eq!(instruction("PAGE").checkbox(), None);
    }
}
