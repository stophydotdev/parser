use super::text;
use crate::model::Block;

/// Whether the text is WebVTT, or SubRip: a cue number, then a `-->` timing line.
pub(super) fn detect(bytes: &[u8]) -> bool {
    let text = text::lines(bytes.get(..4096).unwrap_or(bytes));
    let mut lines = text
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty());
    match (lines.next(), lines.next()) {
        (Some(first), _) if first.starts_with("WEBVTT") => true,
        (Some(number), Some(timing)) => {
            number.bytes().all(|byte| byte.is_ascii_digit()) && timing.contains("-->")
        }
        _ => false,
    }
}

/// One paragraph per cue: its start time in bold, then its text without markup tags.
pub(super) fn blocks(bytes: &[u8]) -> Vec<Block> {
    text::lines(bytes)
        .split("\n\n")
        .filter_map(|cue| {
            let mut lines = cue.lines().skip_while(|line| !line.contains("-->"));
            let start = lines.next()?.split("-->").next()?.trim();
            let start = start.split([',', '.']).next().unwrap_or(start);
            let words: Vec<String> = lines.map(without_tags).collect();
            let text = words.join(" ");
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            (!text.is_empty()).then(|| {
                let mut inline = crate::render::Inline::default();
                let bold = crate::render::Emphasis {
                    bold: true,
                    ..Default::default()
                };
                inline.text(start, bold);
                inline.text(" ", Default::default());
                inline.text(&text, Default::default());
                Block::Paragraph(inline.finish())
            })
        })
        .collect()
}

fn without_tags(line: &str) -> String {
    let mut text = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        rest = rest[open..]
            .find('>')
            .map_or("", |close| &rest[open + close + 1..]);
    }
    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render;

    #[test]
    fn reads_srt_and_vtt_cues_with_their_start_times() {
        let srt = b"1\r\n00:00:01,500 --> 00:00:03,000\r\nHello <i>there</i>,\r\nfriend.\r\n\r\n2\r\n00:01:02,000 --> 00:01:04,000\r\n*Music*\r\n";
        assert!(detect(srt));
        assert_eq!(
            render::markdown(&blocks(srt)).unwrap(),
            "**00:00:01** Hello there, friend.\n\n**00:01:02** \\*Music\\*"
        );
        let vtt = b"WEBVTT\n\nNOTE skip me\n\nintro\n00:00.000 --> 00:02.000 align:start\n<v Ana>Hi</v>\n";
        assert!(detect(vtt));
        assert_eq!(render::markdown(&blocks(vtt)).unwrap(), "**00:00** Hi");
        assert!(!detect(b"1\n2\n3\n"));
    }
}
