from __future__ import annotations

import pickle
from collections.abc import Callable
from pathlib import Path

import pytest

from stophy_parser import (
    Attributes,
    Chunk,
    Document,
    Entry,
    ErrorKind,
    Format,
    Heading,
    Image,
    Link,
    Ocr,
    ParseError,
    Render,
    page_images,
    page_links,
    page_count,
    parse,
)

SAMPLE_PDF = Path(__file__).resolve().parents[3] / "tests" / "fixtures" / "sample.pdf"

ARTICLE = b"""<!doctype html>
<html lang="en">
<head>
<title>Rain in March</title>
<meta name="description" content="How much rain fell in the valley.">
<meta name="author" content="Ana Lima">
<meta property="og:type" content="article">
</head>
<body>
<nav><a href="/">Home</a> <a href="/weather">Weather</a></nav>
<article>
<h1>Rain in March</h1>
<p>March brought <a href="data/rain.csv">twice the usual rain</a> to the valley, the most
since records began in 1950. Rivers rose for three weeks and two bridges closed.</p>
<img src="/images/chart.png" alt="Rainfall by week">
<h2>What comes next</h2>
<p>Forecasters expect a drier April, with rain on about one day in four and temperatures
near the seasonal average for the valley.</p>
<aside class="newsletter"><p>Sign up for the weekly weather newsletter.</p></aside>
</article>
<footer><p>Copyright the Valley News.</p></footer>
</body>
</html>"""

BASE_URL = "https://news.example/2024/03/rain"


def test_pdf_pages_come_back_with_the_numbers_a_reader_sees() -> None:
    document = parse(SAMPLE_PDF.read_bytes())

    assert document.total_pages == len(document.pages) == 101
    assert [page.number for page in document.pages] == list(range(1, 102))
    assert document.pages[0].markdown
    assert all(page.html is None and page.raw_html is None and page.ocr is Ocr.NOT_NEEDED for page in document.pages)
    assert document.chunks == ()


def test_a_scanned_pdf_page_comes_back_empty_and_needing_ocr() -> None:
    content = b"q 200 0 0 200 0 0 cm /Im1 Do Q"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200]"
        b" /Resources << /XObject << /Im1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray"
        b" /BitsPerComponent 8 /Filter /ASCIIHexDecode /Length 9 >>\nstream\n40C0C040>\nendstream",
        b"<< /Length %d >>\nstream\n%s\nendstream" % (len(content), content),
    ]
    pdf = b"%PDF-1.4\n"
    offsets = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(pdf))
        pdf += b"%d 0 obj\n%s\nendobj\n" % (number, body)
    xref = len(pdf)
    pdf += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    pdf += b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    pdf += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref)

    (page,) = parse(pdf).pages

    assert (page.markdown, page.ocr) == ("", Ocr.NEEDED)


def test_a_path_reads_the_file_and_any_bytes_like_input_reads_the_same() -> None:
    from_bytes = parse(SAMPLE_PDF.read_bytes())

    assert parse(SAMPLE_PDF) == from_bytes
    assert parse(str(SAMPLE_PDF)) == from_bytes
    assert parse(bytearray(SAMPLE_PDF.read_bytes())) == from_bytes
    assert parse(memoryview(SAMPLE_PDF.read_bytes())) == from_bytes


def test_pages_takes_a_range_or_one_page() -> None:
    document = parse(SAMPLE_PDF, pages=(2, 4))

    assert [page.number for page in document.pages] == [2, 3, 4]
    assert document.total_pages == 101
    assert parse(SAMPLE_PDF, pages=1) == parse(SAMPLE_PDF, pages=(1, 1))


def test_a_web_page_resolves_its_links_and_images_against_the_base_url() -> None:
    document = parse(ARTICLE, base_url=BASE_URL)
    markdown = document.pages[0].markdown

    assert "twice the usual rain" in markdown
    assert "Home" not in markdown
    assert Link(url="https://news.example/2024/03/data/rain.csv", text="twice the usual rain") in document.links
    assert document.images == (Image(url="https://news.example/images/chart.png", alt="Rainfall by week"),)
    assert document.outline == (Heading(level=2, text="What comes next", page=1),)
    assert document.metadata.title == "Rain in March"
    assert document.metadata.language == "en"
    assert document.metadata.author == "Ana Lima"
    assert document.metadata.description == "How much rain fell in the valley."


def test_include_tags_exclude_tags_and_only_main_content_choose_what_converts() -> None:
    excluded = parse(ARTICLE, include_tags=["article"], exclude_tags=[".newsletter"]).pages[0].markdown
    whole = parse(ARTICLE, base_url=BASE_URL, only_main_content=False)

    assert "twice the usual rain" in excluded
    assert "newsletter" not in excluded
    assert "Copyright" not in excluded
    assert Link(url="https://news.example/weather", text="Weather") in whole.links


def test_html_and_raw_html_formats_fill_each_page() -> None:
    page = parse(ARTICLE, formats=["markdown", "html", "rawHtml"]).pages[0]

    assert page.html is not None
    assert "<h2>What comes next</h2>" in page.html
    assert page.raw_html == ARTICLE.decode()
    assert parse(ARTICLE).pages[0].raw_html is None


def test_an_unknown_output_format_is_a_value_error() -> None:
    with pytest.raises(ValueError, match="screenshot"):
        parse(ARTICLE, formats=["screenshot"])  # type: ignore[list-item]


def test_chunk_chars_splits_the_markdown_into_cited_chunks() -> None:
    chunks = parse(ARTICLE, chunk_chars=200).chunks

    assert len(chunks) >= 2
    assert all(isinstance(chunk, Chunk) for chunk in chunks)
    assert chunks[0].first_page == chunks[0].last_page == 1
    assert chunks[-1].headings == ("What comes next",)


def test_input_format_reads_csv_that_detection_would_not() -> None:
    data = b"city,rain\nLisbon,31\n"

    assert parse(data).pages[0].markdown == "city,rain\nLisbon,31"
    assert "| city | rain |" in parse(data, input_format="csv").pages[0].markdown
    assert parse(data, input_format=Format.CSV) == parse(data, input_format="csv")


def test_page_count_counts_what_parse_would_return() -> None:
    assert page_count(SAMPLE_PDF) == 101
    assert page_count(b"<!doctype html><p>One page.</p>") == 1
    assert page_count(b"id\n" + b"1\n" * 1500, input_format="csv") == 2
    with pytest.raises(ParseError) as error:
        page_count(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1")
    assert error.value.kind == "legacy_office"


def test_feeds_and_sitemaps_list_their_entries() -> None:
    sitemap = parse(
        b'<sitemapindex xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">'
        b"<sitemap><loc>https://news.example/s1.xml</loc><lastmod>2024-03-01</lastmod></sitemap>"
        b"</sitemapindex>"
    )
    rss = parse(
        b"<rss><channel><item><title>Rain</title><link>https://news.example/rain</link>"
        b"<pubDate>Fri, 01 Mar 2024 08:00:00 GMT</pubDate></item></channel></rss>"
    )

    assert sitemap.entries == (Entry("https://news.example/s1.xml", None, "2024-03-01", True),)
    assert rss.entries == (
        Entry("https://news.example/rain", "Rain", "Fri, 01 Mar 2024 08:00:00 GMT", False),
    )
    assert not rss.truncated
    assert parse(ARTICLE).entries == ()


def test_content_type_names_a_web_page_and_its_charset() -> None:
    cyrillic = "<p>Съешь же ещё этих мягких французских булок</p>".encode("windows-1251")

    markdown = parse(cyrillic, content_type="text/html; charset=windows-1251").pages[0].markdown

    assert markdown == "Съешь же ещё этих мягких французских булок"


@pytest.mark.parametrize("format", list(Format))
def test_the_library_reads_every_format_name(format: Format) -> None:
    try:
        parse(b"plain words", input_format=format)
    except ParseError:
        pass


def test_an_unknown_format_name_is_a_value_error() -> None:
    with pytest.raises(ValueError, match="pdf2"):
        parse(b"plain words", input_format="pdf2")


def test_images_attributes_and_the_render_signal_reach_python() -> None:
    document = parse(ARTICLE, base_url=BASE_URL, images="omit", attributes=[("article a", "href")])

    assert document.images == ()
    assert "![" not in document.pages[0].markdown
    assert document.attributes == (
        Attributes(selector="article a", attribute="href", values=("data/rain.csv",)),
    )
    assert document.pages[0].render is Render.NOT_NEEDED
    assert document.truncated is False

    shell = parse(b"<html><body><div id=app>Loading...</div><script src=app.js></script>")
    assert shell.pages[0].render is Render.NEEDED


def test_page_links_list_every_link_on_the_page() -> None:
    assert page_links(ARTICLE, base_url=BASE_URL) == [
        "https://news.example/",
        "https://news.example/weather",
        "https://news.example/2024/03/data/rain.csv",
    ]


def test_page_images_list_every_image_on_the_page() -> None:
    assert page_images(ARTICLE, base_url=BASE_URL) == [
        "https://news.example/images/chart.png",
    ]


def test_include_tags_takes_a_list_not_a_bare_selector() -> None:
    with pytest.raises(TypeError):
        parse(ARTICLE, include_tags="article")


@pytest.mark.parametrize(
    ("convert", "kind"),
    [
        (lambda: parse(SAMPLE_PDF, pages=0), "invalid_page_range"),
        (lambda: parse(SAMPLE_PDF, pages=-1), "invalid_page_range"),
        (lambda: parse(SAMPLE_PDF, pages=(2, 1)), "invalid_page_range"),
        (lambda: parse(SAMPLE_PDF, pages=(999, 1000)), "page_out_of_range"),
        (lambda: parse(ARTICLE, include_tags=["a:hover"]), "invalid_selector"),
        (lambda: parse(ARTICLE, max_output_bytes=64), "output_too_large"),
        (lambda: parse(b"{\\rtf1 " + b"{" * 5000), "too_large"),
        (lambda: parse(b"not a word document", input_format="docx"), "unreadable"),
        (lambda: parse(b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"), "legacy_office"),
    ],
)
def test_errors_say_their_kind(convert: Callable[[], Document], kind: ErrorKind) -> None:
    with pytest.raises(ParseError) as raised:
        convert()

    assert raised.value.kind == kind
    assert isinstance(raised.value, ValueError)
    assert str(raised.value)


def test_a_parser_error_survives_pickling_across_processes() -> None:
    error = ParseError("too_large", "document exceeds the size limits for safe extraction")

    copy = pickle.loads(pickle.dumps(error))

    assert (copy.kind, str(copy)) == (error.kind, str(error))
