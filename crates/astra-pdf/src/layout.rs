use pdf_oxide::layout::TextSpan;

pub(super) fn markdown(spans: &[TextSpan]) -> String {
    let mut output = String::new();
    let mut previous: Option<&TextSpan> = None;
    for span in spans {
        let text = span.text.trim();
        if text.is_empty() {
            continue;
        }
        let separator = previous.map_or("", |last| separator(last, span));
        output.push_str(separator);
        output.push_str(text);
        previous = Some(span);
    }
    output
}

fn separator(last: &TextSpan, next: &TextSpan) -> &'static str {
    let font_size = last.font_size.abs().max(next.font_size.abs()).max(1.0);
    let gap = next.bbox.x - (last.bbox.x + last.bbox.width);
    let vertical = (last.bbox.y - next.bbox.y).abs();
    if vertical > font_size * 1.6 || (vertical > font_size * 0.35 && gap > font_size * 2.0) {
        "\n\n"
    } else if vertical > font_size * 0.35 {
        "\n"
    } else if gap > font_size * 0.1
        || last.text.ends_with(char::is_whitespace)
        || next.text.starts_with(char::is_whitespace)
    {
        " "
    } else {
        ""
    }
}
