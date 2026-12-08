use super::links;

const MAX_URL: usize = 2048;

/// Whether a field instruction shows a page number, which the Markdown has no pages for.
pub(super) fn is_page_number(instruction: &str) -> bool {
    instruction
        .split_whitespace()
        .next()
        .is_some_and(|keyword| {
            ["PAGE", "NUMPAGES", "SECTIONPAGES"]
                .iter()
                .any(|page| keyword.eq_ignore_ascii_case(page))
        })
}

/// Whether text is what remains of a page number line, such as `Page of`, once its numbers
/// are gone.
pub(super) fn is_page_label(text: &str) -> bool {
    text.split(|ch: char| !ch.is_alphanumeric()).all(|word| {
        word.is_empty() || word.eq_ignore_ascii_case("page") || word.eq_ignore_ascii_case("of")
    })
}

/// Reads the link target of a `HYPERLINK` field instruction, or of a `REF` cross-reference
/// that its `\h` switch makes a link.
pub(super) fn hyperlink_target(instruction: &str) -> Option<String> {
    #[derive(Clone, Copy, Default)]
    enum Argument {
        #[default]
        Target,
        Bookmark,
        Skipped,
    }
    let mut rest = instruction.trim_start();
    let keyword = rest.split_whitespace().next()?;
    let reference = keyword.eq_ignore_ascii_case("REF");
    if !reference && !keyword.eq_ignore_ascii_case("HYPERLINK") {
        return None;
    }
    rest = &rest[keyword.len()..];
    let (mut target, mut bookmark, mut linked) = (None, None, !reference);
    let mut next = Argument::Target;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(switch) = rest.strip_prefix('\\') {
            let name = switch.chars().next()?;
            linked |= name == 'h';
            next = match name {
                'l' => Argument::Bookmark,
                'o' | 't' | '*' | '#' | '@' => Argument::Skipped,
                _ => Argument::Target,
            };
            rest = &switch[name.len_utf8()..];
            continue;
        }
        let (argument, remainder) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        rest = remainder;
        match std::mem::take(&mut next) {
            Argument::Target => target = target.or(Some(argument)),
            Argument::Bookmark => bookmark = bookmark.or(Some(argument)),
            Argument::Skipped => {}
        }
    }
    if reference {
        return target.filter(|_| linked).map(links::internal);
    }
    target
        .map(|target| target.replace("\\\\", "\\"))
        .or_else(|| bookmark.map(links::internal))
}

pub(super) fn is_safe_url(url: &str) -> bool {
    let scheme = url
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    !url.is_empty()
        && url.len() <= MAX_URL
        && !matches!(scheme.as_deref(), Some("javascript" | "vbscript" | "data"))
}
