use quick_xml::NsReader;
use quick_xml::escape::unescape;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

const DUBLIN_CORE: &str = "http://purl.org/dc/elements/1.1/";

/// A title with its runs of whitespace collapsed, as a browser shows `<title>`, or `None`
/// when it is blank.
pub(super) fn clean(title: &str) -> Option<String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// The first Dublin Core `title` in Office or OpenDocument metadata, read no further than
/// the start of the document body.
pub(super) fn dublin_core(xml: &[u8]) -> Option<String> {
    let mut reader = NsReader::from_reader(xml);
    loop {
        match reader.read_resolved_event().ok()? {
            (ResolveResult::Bound(namespace), Event::Start(element))
                if namespace.0 == DUBLIN_CORE && element.local_name().as_ref() == "title" =>
            {
                let text = reader.read_text(element.name()).ok()?;
                return clean(&unescape(text.as_ref()).ok()?);
            }
            (_, Event::Start(element)) if element.local_name().as_ref() == "body" => return None,
            (_, Event::Eof) => return None,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clean, dublin_core};

    #[test]
    fn titles_collapse_whitespace_and_blank_ones_are_absent() {
        assert_eq!(
            clean("\n  Annual\n report  "),
            Some("Annual report".to_owned())
        );
        assert_eq!(clean(" \t\n"), None);
    }

    #[test]
    fn reads_the_dublin_core_title_by_namespace() {
        let core = r#"<cp:coreProperties xmlns:cp="urn:cp" xmlns:t="http://purl.org/dc/elements/1.1/"><x:title xmlns:x="urn:other">No</x:title><t:title>Q1 &amp; Q2</t:title></cp:coreProperties>"#;
        assert_eq!(dublin_core(core.as_bytes()), Some("Q1 & Q2".to_owned()));
        let flat = r#"<office:document xmlns:office="urn:office" xmlns:dc="http://purl.org/dc/elements/1.1/"><office:body><dc:title>Body</dc:title></office:body></office:document>"#;
        assert_eq!(dublin_core(flat.as_bytes()), None);
    }
}
