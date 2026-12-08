use std::collections::BTreeMap;

use super::text::escape;
use super::xml::{Node, Result, Xml, local, number};
use crate::model::Block;

/// The most cells a chart's data table may have, so sparse point indices cannot blow it up.
const MAX_CELLS: usize = 1 << 20;

#[derive(Default)]
struct Series {
    name: Option<String>,
    categories: BTreeMap<i64, String>,
    values: BTreeMap<i64, String>,
}

#[derive(Default)]
struct Points {
    points: BTreeMap<i64, String>,
    format: Option<String>,
}

/// A chart's title and its cached data as a table of categories by series.
pub(super) fn blocks(text: &str) -> Result<Vec<Block>> {
    let mut xml = Xml::new(text);
    let mut parents: Vec<String> = Vec::new();
    let mut title = String::new();
    let mut series = Vec::new();
    loop {
        match xml.next()? {
            Node::Open(element) => match local(&element) {
                "title" if parents.last().is_some_and(|parent| parent == "chart") => {
                    title = rich_text(&mut xml)?;
                }
                "ser" => series.push(read_series(&mut xml)?),
                "txPr" | "spPr" | "extLst" | "externalData" => xml.skip(&element)?,
                name => parents.push(name.to_owned()),
            },
            Node::Close => {
                parents.pop();
            }
            Node::Eof => break,
            Node::Leaf(_) | Node::Text(_) => {}
        }
    }
    let mut blocks = Vec::new();
    if !title.is_empty() {
        blocks.push(Block::Paragraph(escape(&title)));
    }
    if let Some(table) = table(&series) {
        blocks.push(Block::Table(table));
    }
    Ok(blocks)
}

fn rich_text(xml: &mut Xml) -> Result<String> {
    let mut words = Vec::new();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "t" | "v" if open => {
                words.push(xml.text()?);
                true
            }
            _ => false,
        })
    })?;
    Ok(words
        .concat()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" "))
}

fn read_series(xml: &mut Xml) -> Result<Series> {
    let mut series = Series::default();
    xml.descend(|xml, element, open| {
        if !open {
            return Ok(false);
        }
        Ok(match local(element) {
            "tx" if series.name.is_none() => {
                series.name = Some(rich_text(xml)?);
                true
            }
            "cat" | "xVal" => {
                let Points { points, format } = points(xml)?;
                series.categories = formatted(points, format.as_deref());
                true
            }
            "val" | "yVal" => {
                let Points { points, format } = points(xml)?;
                series.values = formatted(points, format.as_deref());
                true
            }
            "dLbls" | "dLbl" | "spPr" | "txPr" | "extLst" | "trendline" | "errBars" => {
                xml.skip(element)?;
                true
            }
            _ => false,
        })
    })?;
    Ok(series)
}

fn points(xml: &mut Xml) -> Result<Points> {
    let mut points = Points::default();
    xml.descend(|xml, element, open| {
        Ok(match local(element) {
            "pt" if open => {
                let index = number(element, "idx").unwrap_or(0);
                let value = rich_text(xml)?;
                points.points.entry(index).or_insert(value);
                true
            }
            "formatCode" if open => {
                let code = xml.text()?;
                points.format.get_or_insert(code);
                true
            }
            _ => false,
        })
    })?;
    Ok(points)
}

fn formatted(points: BTreeMap<i64, String>, code: Option<&str>) -> BTreeMap<i64, String> {
    points
        .into_iter()
        .map(|(index, value)| (index, format(&value, code)))
        .collect()
}

/// A cached number as its Excel format code shows it. Covers fixed and
/// optional decimals, percentages, thousands separators, and dollar signs;
/// other codes, such as dates, keep the cached value.
fn format(value: &str, code: Option<&str>) -> String {
    let (Ok(number), Some(code)) = (value.trim().parse::<f64>(), code) else {
        return tidy(value);
    };
    let section = code.split(';').next().unwrap_or_default();
    let mut pattern = String::new();
    let mut chars = section.chars();
    while let Some(character) = chars.next() {
        match character {
            '"' => chars.by_ref().take_while(|&c| c != '"').for_each(drop),
            '[' => chars.by_ref().take_while(|&c| c != ']').for_each(drop),
            '\\' | '_' | '*' => {
                chars.next();
            }
            character => pattern.push(character),
        }
    }
    if !pattern.contains(['0', '#'])
        || pattern.contains(['E', 'e', 'y', 'm', 'd', 'h', 's', '@', '/'])
    {
        return tidy(value);
    }
    let percent = pattern.contains('%');
    let decimals = pattern.split_once('.').map_or("", |(_, rest)| rest);
    let required = decimals.chars().take_while(|&c| c == '0').count();
    let allowed = decimals
        .chars()
        .take_while(|&c| matches!(c, '0' | '#' | '?'))
        .count();
    let scaled = if percent { number * 100.0 } else { number };
    let mut digits = format!("{:.*}", allowed, scaled.abs());
    if allowed > required {
        let point = digits.find('.').unwrap_or(digits.len());
        while digits.len() > point + 1 + required && digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') {
            digits.pop();
        }
    }
    if pattern.contains("#,#") || pattern.contains("0,0") || pattern.contains("#,0") {
        let point = digits.find('.').unwrap_or(digits.len());
        let (whole, fraction) = digits.split_at(point);
        let mut grouped = String::new();
        for (position, digit) in whole.chars().enumerate() {
            if position > 0 && (whole.len() - position) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(digit);
        }
        digits = grouped + fraction;
    }
    let negative = scaled < 0.0 && digits.chars().any(|c| c.is_ascii_digit() && c != '0');
    format!(
        "{}{}{digits}{}",
        if negative { "-" } else { "" },
        if section.contains('$') { "$" } else { "" },
        if percent { "%" } else { "" }
    )
}

fn table(series: &[Series]) -> Option<Vec<Vec<String>>> {
    let mut indices: Vec<i64> = series
        .iter()
        .flat_map(|series| series.values.keys().chain(series.categories.keys()))
        .copied()
        .collect();
    indices.sort_unstable();
    indices.dedup();
    if indices.is_empty()
        || series.iter().all(|series| series.values.is_empty())
        || indices.len().saturating_mul(series.len() + 1) > MAX_CELLS
    {
        return None;
    }
    let lookup = |points: &BTreeMap<i64, String>, index: i64| {
        points
            .get(&index)
            .map_or_else(String::new, |value| escape(value))
    };
    let mut header = vec![String::new()];
    header.extend(
        series
            .iter()
            .map(|series| escape(series.name.as_deref().unwrap_or_default())),
    );
    let mut rows = vec![header];
    for index in indices {
        let mut row = vec![
            series
                .iter()
                .map(|series| lookup(&series.categories, index))
                .find(|category| !category.is_empty())
                .unwrap_or_default(),
        ];
        row.extend(series.iter().map(|series| lookup(&series.values, index)));
        rows.push(row);
    }
    Some(rows)
}

/// Rounds away binary floating-point noise such as `0.30000000000000004`.
fn tidy(value: &str) -> String {
    match value.parse::<f64>() {
        Ok(number) if number.is_finite() && number.abs() < 1e12 && value.len() > 12 => {
            ((number * 1e9).round() / 1e9).to_string()
        }
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{blocks, format};

    #[test]
    fn formats_numbers_like_their_format_codes() {
        let cases = [
            ("79.626390104", "0.0", "79.6"),
            ("0.256", "0%", "26%"),
            ("1234567.891", r##""$"#,##0.00"##, "$1,234,567.89"),
            ("-2.5", "#,##0.##", "-2.5"),
            ("3", "0.0#", "3.0"),
            ("45291", "mm/dd/yyyy", "45291"),
            ("12.5", "General", "12.5"),
        ];
        for (value, code, expected) in cases {
            assert_eq!(format(value, Some(code)), expected, "{value} as {code}");
        }
        assert_eq!(format("0.30000000000000004", None), "0.3");
    }
    use crate::model::Block;

    #[test]
    fn reads_title_and_cached_series() {
        let chart = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart>
            <c:title><c:tx><c:rich><a:p><a:r><a:t>Injuries by year</a:t></a:r></a:p></c:rich></c:tx></c:title>
            <c:plotArea><c:barChart>
              <c:ser><c:tx><c:strRef><c:strCache><c:pt idx="0"><c:v>Falls</c:v></c:pt></c:strCache></c:strRef></c:tx>
                <c:cat><c:strRef><c:strCache><c:pt idx="0"><c:v>2023</c:v></c:pt><c:pt idx="1"><c:v>2024</c:v></c:pt></c:strCache></c:strRef></c:cat>
                <c:val><c:numRef><c:numCache><c:formatCode>General</c:formatCode><c:pt idx="0"><c:v>12</c:v></c:pt><c:pt idx="1"><c:v>0.30000000000000004</c:v></c:pt></c:numCache></c:numRef></c:val></c:ser>
            </c:barChart><c:valAx><c:title><c:tx><c:rich><a:p><a:r><a:t>Count</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx></c:plotArea>
        </c:chart></c:chartSpace>"#;
        let row = |cells: [&str; 2]| cells.map(String::from).to_vec();
        assert_eq!(
            blocks(chart).unwrap(),
            [
                Block::Paragraph("Injuries by year".into()),
                Block::Table(vec![
                    row(["", "Falls"]),
                    row(["2023", "12"]),
                    row(["2024", "0.3"])
                ]),
            ]
        );
    }
}
