use super::content::Selection;
use super::parse::{DROPPED, Document, HIDDEN, SPACE};
use super::references::{is_addressable, is_followable};
use super::tag::Tag;
use super::url;

/// Writes the selected content as HTML that keeps only meaning: semantic elements without
/// attributes, links with a resolved `href`, images with a resolved `src` and their `alt`,
/// and the language of code blocks. Scripts, styles, forms, hidden and removed elements
/// are gone, and other elements give way to their children.
pub(super) fn html(document: &Document, selection: &Selection, base: Option<&str>) -> String {
    let mut writer = Writer {
        document,
        selection,
        base,
        out: String::new(),
    };
    for &root in &selection.roots {
        if root == 0 {
            writer.children(0);
        } else {
            writer.node(root as usize);
        }
    }
    writer.out
}

struct Writer<'a> {
    document: &'a Document,
    selection: &'a Selection,
    base: Option<&'a str>,
    out: String,
}

impl Writer<'_> {
    fn children(&mut self, index: usize) {
        let end = self.document.nodes[index].end as usize;
        let mut child = index + 1;
        while child < end {
            self.node(child);
            child = self.document.nodes[child].end as usize;
        }
    }

    fn node(&mut self, index: usize) {
        let node = self.document.nodes[index];
        if self.selection.removed[index] || node.flags & (HIDDEN | DROPPED) != 0 {
            return;
        }
        match node.tag {
            Tag::Text if node.flags & SPACE != 0 => self.out.push(' '),
            Tag::Text => escape(self.document.str(node.value), &mut self.out),
            Tag::Br => self.out.push_str("<br>"),
            Tag::Hr => self.out.push_str("<hr>"),
            Tag::Img => {
                let source = self.document.str(node.value).trim();
                if is_addressable(source) {
                    self.out.push_str("<img src=\"");
                    escape(&url::resolve(self.base, source), &mut self.out);
                    self.out.push_str("\" alt=\"");
                    escape(self.document.str(node.label).trim(), &mut self.out);
                    self.out.push_str("\">");
                }
            }
            Tag::A => {
                let href = self.document.str(node.value).trim();
                if is_followable(href) {
                    self.out.push_str("<a href=\"");
                    escape(&url::resolve(self.base, href), &mut self.out);
                    self.out.push_str("\">");
                    self.children(index);
                    self.out.push_str("</a>");
                } else {
                    self.children(index);
                }
            }
            tag => match element_name(tag) {
                Some(name) => {
                    self.out.push('<');
                    self.out.push_str(name);
                    let language = self.document.str(node.label);
                    if matches!(tag, Tag::Pre | Tag::Code) && !language.is_empty() {
                        self.out.push_str(" class=\"language-");
                        escape(language, &mut self.out);
                        self.out.push('"');
                    }
                    self.out.push('>');
                    self.children(index);
                    self.out.push_str("</");
                    self.out.push_str(name);
                    self.out.push('>');
                }
                None => self.children(index),
            },
        }
    }
}

/// The name an element keeps in cleaned HTML, or `None` when only its children stay.
fn element_name(tag: Tag) -> Option<&'static str> {
    Some(match tag {
        Tag::P => "p",
        Tag::H1 => "h1",
        Tag::H2 => "h2",
        Tag::H3 => "h3",
        Tag::H4 => "h4",
        Tag::H5 => "h5",
        Tag::H6 => "h6",
        Tag::Ul | Tag::Menu => "ul",
        Tag::Ol => "ol",
        Tag::Li => "li",
        Tag::Dl => "dl",
        Tag::Dt => "dt",
        Tag::Dd => "dd",
        Tag::Table => "table",
        Tag::Caption => "caption",
        Tag::Thead => "thead",
        Tag::Tbody => "tbody",
        Tag::Tfoot => "tfoot",
        Tag::Tr => "tr",
        Tag::Th => "th",
        Tag::Td => "td",
        Tag::Blockquote => "blockquote",
        Tag::Pre => "pre",
        Tag::Code | Tag::Tt => "code",
        Tag::Kbd => "kbd",
        Tag::Samp => "samp",
        Tag::Strong | Tag::B => "strong",
        Tag::Em | Tag::I => "em",
        Tag::S | Tag::Del => "del",
        Tag::Figure => "figure",
        Tag::Figcaption => "figcaption",
        Tag::Article => "article",
        Tag::Section => "section",
        Tag::Main => "main",
        Tag::Header => "header",
        Tag::Footer => "footer",
        Tag::Aside => "aside",
        Tag::Nav => "nav",
        Tag::Address => "address",
        Tag::Details => "details",
        Tag::Summary => "summary",
        Tag::Div | Tag::Center | Tag::Hgroup => "div",
        _ => return None,
    })
}

fn escape(text: &str, out: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse::parse;
    use super::*;

    #[test]
    fn keeps_meaning_and_drops_presentation() {
        let html = r##"<div class="x" style="color:red" onclick="go()"><h2 id="h">A &amp; B</h2>
<p>See <a href="/doc" title="t">the <b>docs</b></a><span> now</span>.<script>bad()</script></p>
<img src="pic.png" alt='say "hi"'><a href="#top">top</a><form><input></form>
<pre class="language-rust"><code>let x = 1 &lt; 2;</code></pre><p hidden>secret</p></div>"##;
        let document = parse(html, false).unwrap();
        assert_eq!(
            super::html(
                &document,
                &Selection::whole(&document),
                Some("https://a.example/b/")
            ),
            "<div><h2>A &amp; B</h2> <p>See <a href=\"https://a.example/doc\">the \
             <strong>docs</strong></a> now.</p> <img src=\"https://a.example/b/pic.png\" \
             alt=\"say &quot;hi&quot;\">top <pre class=\"language-rust\"><code>let x = 1 &lt; \
             2;</code></pre></div>"
        );
    }
}
