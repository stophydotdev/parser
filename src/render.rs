use std::fmt::Write;

use crate::model::{Block, Cell, ListItem};

/// Renders blocks as GitHub-flavored Markdown, with grids as HTML tables so merged
/// cells survive.
pub(crate) fn markdown(blocks: &[Block]) -> String {
    let mut output = String::new();
    for block in blocks {
        if !output.is_empty() {
            output.push_str("\n\n");
        }
        match block {
            Block::Heading { level, text } => {
                output.extend(std::iter::repeat_n('#', usize::from(*level)));
                output.push(' ');
                output.push_str(&text.replace('\n', " "));
            }
            Block::Paragraph(text) => output.push_str(text),
            Block::List(items) => list(&mut output, items),
            Block::Table(rows) => {
                let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
                table(
                    &mut output,
                    rows.iter().map(|row| row.iter().map(String::as_str)),
                    columns,
                );
            }
            Block::Grid(rows) => grid(&mut output, rows),
            Block::Image { alt } => image(&mut output, alt),
            Block::Code { language, text } => code(&mut output, language.as_deref(), text),
            Block::Quote(blocks) => quote(&mut output, blocks),
        }
    }
    output
}

/// Writes rows of cells as a Markdown table whose first row is the header. A header
/// shorter than `columns` is padded with empty cells; shorter rows below it are left
/// short, as Markdown fills them in, so one wide row cannot multiply the output.
pub(crate) fn table<'a, Row>(
    output: &mut String,
    rows: impl IntoIterator<Item = Row>,
    columns: usize,
) where
    Row: IntoIterator<Item = &'a str>,
{
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push('|');
        let mut cells = row.into_iter();
        for _ in 0..columns {
            let cell = match cells.next() {
                Some(cell) => cell,
                None if index == 0 => "",
                None => break,
            };
            output.push(' ');
            if memchr::memchr2(b'|', b'\n', cell.as_bytes()).is_some() {
                for character in cell.chars() {
                    match character {
                        '|' => output.push_str("\\|"),
                        '\n' => output.push(' '),
                        _ => output.push(character),
                    }
                }
            } else {
                output.push_str(cell);
            }
            output.push_str(" |");
        }
        if index == 0 {
            output.push_str("\n|");
            output.push_str(&" --- |".repeat(columns));
        }
    }
}

/// Writes an HTML table with one row per line and spaces around each cell's text.
fn grid(output: &mut String, rows: &[Vec<Cell>]) {
    output.push_str("<table>");
    for row in rows {
        output.push_str("\n<tr>");
        for cell in row {
            output.push_str(" <td");
            if cell.colspan > 1 {
                let _ = write!(output, " colspan=\"{}\"", cell.colspan);
            }
            if cell.rowspan > 1 {
                let _ = write!(output, " rowspan=\"{}\"", cell.rowspan);
            }
            output.push_str("> ");
            for character in cell.text.chars() {
                match character {
                    '&' => output.push_str("&amp;"),
                    '<' => output.push_str("&lt;"),
                    '>' => output.push_str("&gt;"),
                    '\n' => output.push(' '),
                    _ => output.push(character),
                }
            }
            output.push_str(" </td>");
        }
        output.push_str(" </tr>");
    }
    output.push_str("\n</table>");
}

/// Writes list items, indenting each nested item under its parent's text so
/// that Markdown keeps the nesting. An item nests at most one level deeper
/// than the item before it.
fn list(output: &mut String, items: &[ListItem]) {
    struct Level {
        indent: usize,
        ordered: bool,
        number: usize,
        content: usize,
    }
    let mut levels: Vec<Level> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        let depth = usize::from(item.depth).min(levels.len());
        let continues = levels
            .get(depth)
            .is_some_and(|level| level.ordered == item.ordered);
        levels.truncate(depth + usize::from(continues));
        if continues && let Some(level) = levels.last_mut() {
            level.number += 1;
        } else {
            let indent = levels.last().map_or(0, |parent| parent.content);
            levels.push(Level {
                indent,
                ordered: item.ordered,
                number: 1,
                content: indent,
            });
        }
        let Some(level) = levels.last_mut() else {
            continue;
        };
        let marker = match item.label.as_deref() {
            Some(label) if is_ordered_marker(label) => label.to_owned(),
            None if level.ordered => format!("{}.", level.number),
            _ => "-".to_owned(),
        };
        level.content = level.indent + marker.len() + 1;
        output.extend(std::iter::repeat_n(' ', level.indent));
        output.push_str(&marker);
        output.push(' ');
        if let Some(label) = item.label.as_deref().filter(|_| marker == "-") {
            output.push_str(label);
            if !item.text.is_empty() {
                output.push(' ');
            }
        }
        for (line_index, line) in item.text.lines().enumerate() {
            if line_index > 0 {
                output.push('\n');
                output.extend(std::iter::repeat_n(' ', level.content));
            }
            output.push_str(line.trim());
        }
    }
}

fn image(output: &mut String, alt: &str) {
    output.push_str("![");
    output.push_str(&alt.replace(['[', ']'], "").replace('\n', " "));
    output.push_str("]()");
}

fn code(output: &mut String, language: Option<&str>, text: &str) {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    output.push_str(&fence);
    output.push_str(language.unwrap_or_default());
    output.push('\n');
    output.push_str(text);
    output.push('\n');
    output.push_str(&fence);
}

fn quote(output: &mut String, blocks: &[Block]) {
    for (index, line) in markdown(blocks).split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push('>');
        if !line.is_empty() {
            output.push(' ');
            output.push_str(line);
        }
    }
}

fn is_ordered_marker(label: &str) -> bool {
    let Some((last, digits)) = label.as_bytes().split_last() else {
        return false;
    };
    (1..=9).contains(&digits.len())
        && digits.iter().all(u8::is_ascii_digit)
        && matches!(last, b'.' | b')')
}

/// Character formatting that Markdown can express.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Emphasis {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

/// Builds one block's inline Markdown from runs of styled text.
///
/// Adjacent runs that share a style merge, whitespace collapses to one space, and emphasis
/// never opens or closes next to whitespace.
#[derive(Debug, Default)]
pub(crate) struct Inline {
    markdown: String,
    open: Vec<(Style, &'static str)>,
    space: Whitespace,
    link: Option<Link>,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
enum Whitespace {
    #[default]
    None,
    Space,
    Line,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Style {
    Bold,
    Italic,
    Strike,
}

#[derive(Debug)]
struct Link {
    destination: String,
    opened: bool,
}

impl Inline {
    /// Appends text, escaping characters Markdown would read as syntax.
    pub(crate) fn text(&mut self, text: &str, emphasis: Emphasis) {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch.is_whitespace() {
                self.space = self.space.max(Whitespace::Space);
                continue;
            }
            self.visible(emphasis);
            match ch {
                '*' | '_' => {
                    let mut run = 1;
                    while chars.next_if_eq(&ch).is_some() {
                        run += 1;
                    }
                    let before = self
                        .markdown
                        .chars()
                        .next_back()
                        .is_some_and(char::is_alphanumeric);
                    let after = chars.peek().is_some_and(|next| next.is_alphanumeric());
                    let touches_delimiter = self
                        .markdown
                        .strip_suffix(['*', '_'])
                        .is_some_and(|rest| !rest.ends_with('\\'))
                        || (!self.open.is_empty() && chars.peek().is_none());
                    let escape = (before != after && (ch == '*' || run < 3)) || touches_delimiter;
                    for _ in 0..run {
                        if escape {
                            self.markdown.push('\\');
                        }
                        self.markdown.push(ch);
                    }
                    continue;
                }
                '`' => self.markdown.push('\\'),
                '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => {
                    self.markdown.push('\\');
                }
                '<' if chars.peek().is_none_or(|next| {
                    next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?')
                }) =>
                {
                    self.markdown.push('\\');
                }
                '[' | ']' if self.link.is_some() => self.markdown.push('\\'),
                '#' | '>' if self.at_line_start() => self.markdown.push('\\'),
                _ => {}
            }
            self.markdown.push(ch);
            while let Some(next) = chars.next_if(|next| {
                !next.is_whitespace()
                    && !matches!(next, '*' | '_' | '`' | '\\' | '<' | '[' | ']' | '#' | '>')
            }) {
                self.markdown.push(next);
            }
        }
    }

    pub(crate) fn line_break(&mut self) {
        self.space = Whitespace::Line;
    }

    pub(crate) fn image(&mut self, alt: &str) {
        let mut markdown = String::new();
        image(&mut markdown, alt);
        self.raw(&markdown);
    }

    /// Appends Markdown that needs no escaping, such as a footnote reference.
    pub(crate) fn raw(&mut self, markdown: &str) {
        if markdown.is_empty() {
            return;
        }
        self.visible(Emphasis::default());
        self.markdown.push_str(markdown);
    }

    /// Links the text that follows until [`Self::end_link`]. Nested links are ignored.
    pub(crate) fn start_link(&mut self, destination: &str) {
        if self.link.is_some() {
            return;
        }
        self.close(Emphasis::default());
        let mut escaped = String::with_capacity(destination.len());
        for ch in destination.chars() {
            match ch {
                ' ' => escaped.push_str("%20"),
                '(' => escaped.push_str("%28"),
                ')' => escaped.push_str("%29"),
                '<' => escaped.push_str("%3C"),
                '>' => escaped.push_str("%3E"),
                _ => escaped.push(ch),
            }
        }
        self.link = Some(Link {
            destination: escaped,
            opened: false,
        });
    }

    pub(crate) fn end_link(&mut self) {
        self.close(Emphasis::default());
        if let Some(link) = self.link.take()
            && link.opened
        {
            self.markdown.push_str("](");
            self.markdown.push_str(&link.destination);
            self.markdown.push(')');
        }
    }

    /// Returns the Markdown, closing any open emphasis or link.
    pub(crate) fn finish(mut self) -> String {
        self.end_link();
        self.markdown
    }

    fn at_line_start(&self) -> bool {
        self.markdown.is_empty() || self.markdown.ends_with('\n')
    }

    fn visible(&mut self, emphasis: Emphasis) {
        self.close(emphasis);
        if !self.markdown.is_empty() {
            match self.space {
                Whitespace::None => {}
                Whitespace::Space => self.markdown.push(' '),
                Whitespace::Line => self.markdown.push('\n'),
            }
        }
        self.space = Whitespace::None;
        if let Some(link) = &mut self.link
            && !link.opened
        {
            self.markdown.push('[');
            link.opened = true;
        }
        for (style, wanted) in [
            (Style::Bold, emphasis.bold),
            (Style::Italic, emphasis.italic),
            (Style::Strike, emphasis.strike),
        ] {
            if wanted && !self.open.iter().any(|(open, _)| *open == style) {
                let after_star = self.markdown.ends_with('*');
                let delimiter = match style {
                    Style::Bold if after_star => "__",
                    Style::Bold => "**",
                    Style::Italic if after_star => "_",
                    Style::Italic => "*",
                    Style::Strike => "~~",
                };
                self.markdown.push_str(delimiter);
                self.open.push((style, delimiter));
            }
        }
    }

    fn close(&mut self, emphasis: Emphasis) {
        let wanted = |style: Style| match style {
            Style::Bold => emphasis.bold,
            Style::Italic => emphasis.italic,
            Style::Strike => emphasis.strike,
        };
        if let Some(first) = self.open.iter().position(|(style, _)| !wanted(*style)) {
            for (_, delimiter) in self.open.drain(first..).rev() {
                self.markdown.push_str(delimiter);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Emphasis, Inline, markdown};
    use crate::model::{Block, Cell, ListItem};

    #[test]
    fn writes_grids_as_html_with_merged_cells() {
        let cell = |text: &str, colspan, rowspan| Cell {
            text: text.to_owned(),
            colspan,
            rowspan,
        };
        let blocks = [
            Block::Paragraph("Before".to_owned()),
            Block::Grid(vec![
                vec![cell("Year", 1, 2), cell("Sales & <costs>", 2, 1)],
                vec![cell("Q1", 1, 1), cell("", 1, 1)],
            ]),
        ];
        assert_eq!(
            markdown(&blocks),
            "Before\n\n<table>\n\
             <tr> <td rowspan=\"2\"> Year </td> <td colspan=\"2\"> Sales &amp; &lt;costs&gt; </td> </tr>\n\
             <tr> <td> Q1 </td> <td>  </td> </tr>\n\
             </table>"
        );
    }

    #[test]
    fn nests_list_items_under_their_parents_text() {
        let item = |depth, ordered, text: &str| ListItem {
            depth,
            ordered,
            label: None,
            text: text.into(),
        };
        let mut items = vec![item(0, true, "Prepare\nthe site")];
        items.extend((0..9).map(|_| item(0, true, "Step")));
        items.extend([
            item(3, false, "Too deep"),
            item(1, true, "Numbered child"),
            item(0, false, "Bullet"),
        ]);
        let rendered = markdown(&[Block::List(items)]);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines[..3], ["1. Prepare", "   the site", "2. Step"]);
        assert_eq!(
            lines[10..],
            [
                "10. Step",
                "    - Too deep",
                "    1. Numbered child",
                "- Bullet"
            ]
        );
    }

    const PLAIN: Emphasis = Emphasis {
        bold: false,
        italic: false,
        strike: false,
    };
    const BOLD: Emphasis = Emphasis {
        bold: true,
        italic: false,
        strike: false,
    };
    const ITALIC: Emphasis = Emphasis {
        bold: false,
        italic: true,
        strike: false,
    };
    const BOLD_ITALIC: Emphasis = Emphasis {
        bold: true,
        italic: true,
        strike: false,
    };

    fn inline(runs: &[(&str, Emphasis)]) -> String {
        let mut inline = Inline::default();
        for (text, emphasis) in runs {
            inline.text(text, *emphasis);
        }
        inline.finish()
    }

    #[test]
    fn emphasis_merges_runs_and_keeps_whitespace_outside_delimiters() {
        assert_eq!(
            inline(&[
                ("A ", PLAIN),
                ("bold", BOLD),
                (" ", PLAIN),
                ("move ", BOLD),
                ("now", PLAIN)
            ]),
            "A **bold move** now"
        );
        assert_eq!(
            inline(&[("x", BOLD_ITALIC), ("y", ITALIC), (" z", PLAIN)]),
            "**_x_**_y_ z"
        );
        assert_eq!(inline(&[("x", BOLD), ("y", BOLD_ITALIC)]), "**x*y***");
        assert_eq!(
            inline(&[("  ", BOLD), ("\tlead", PLAIN), ("  ", BOLD)]),
            "lead"
        );
    }

    #[test]
    fn text_escapes_only_ambiguous_syntax() {
        assert_eq!(
            inline(&[("snake_case *note* Name: ____ 5 * 3 <Insert> #1", PLAIN)]),
            "snake_case \\*note\\* Name: ____ 5 * 3 \\<Insert> #1"
        );
        assert_eq!(inline(&[("# not a heading", PLAIN)]), "\\# not a heading");
    }

    #[test]
    fn literal_asterisks_never_merge_with_emphasis_delimiters() {
        assert_eq!(
            inline(&[("*** IMPORTANT ***", BOLD)]),
            "**\\*\\*\\* IMPORTANT \\*\\*\\***"
        );
        assert_eq!(
            inline(&[("*", ITALIC), ("*", PLAIN), ("Research", ITALIC)]),
            "*\\**\\*_Research_"
        );
        assert_eq!(
            inline(&[("run_nmmb_* templates", PLAIN)]),
            "run_nmmb\\_* templates"
        );
    }

    #[test]
    fn links_wrap_trimmed_text_and_escape_destinations() {
        let mut text = Inline::default();
        text.text("See", PLAIN);
        text.start_link("https://example.gov/a b(1)");
        text.text(" the [rule] ", BOLD);
        text.end_link();
        text.text("now.", PLAIN);
        assert_eq!(
            text.finish(),
            "See [**the \\[rule\\]**](https://example.gov/a%20b%281%29) now."
        );
    }

    #[test]
    fn lists_nest_under_their_parents_and_keep_source_labels() {
        let item = |depth, label: Option<&str>, text: &str| ListItem {
            depth,
            ordered: label.is_some(),
            label: label.map(str::to_owned),
            text: text.to_owned(),
        };
        let blocks = [Block::List(vec![
            item(0, Some("1."), "First"),
            item(1, Some("(a)"), "Sub\nline"),
            item(3, None, "Deep"),
            item(0, Some("10."), "Tenth"),
            item(1, Some("i."), "Roman"),
            item(0, Some("一、"), "Chinese"),
        ])];
        assert_eq!(
            markdown(&blocks),
            "1. First\n   - (a) Sub\n     line\n     - Deep\n10. Tenth\n    - i. Roman\n- 一、 Chinese"
        );
    }
}
