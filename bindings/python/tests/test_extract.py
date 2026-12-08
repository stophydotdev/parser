from __future__ import annotations

import pickle
from collections.abc import Callable
from pathlib import Path

import pytest

from stophy_parser import (
    Chunk,
    Document,
    ErrorKind,
    Format,
    Heading,
    Image,
    Link,
    Ocr,
    ParserError,
    extract,
)

SAMPLE_PDF = Path(__file__).resolve().parents[3] / "tests" / "fixtures" / "sample.pdf"

ARTICLE = b"""<!doctype html>
<html lang="en">
<head>
<title>Rain in March</title>
<meta name="description" content="How much rain fell in the valley.">
<meta name="author" content="Ana Lima">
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
    document = extract(SAMPLE_PDF.read_bytes())

    assert document.total_pages == len(document.pages) == 101
    assert [page.number for page in document.pages] == list(range(1, 102))
    assert document.pages[0].markdown
    assert all(page.html is None and page.ocr is Ocr.NOT_NEEDED for page in document.pages)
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

    (page,) = extract(pdf).pages

    assert (page.markdown, page.ocr) == ("", Ocr.NEEDED)


def test_a_path_reads_the_file_and_any_bytes_like_input_reads_the_same() -> None:
    from_bytes = extract(SAMPLE_PDF.read_bytes())

    assert extract(SAMPLE_PDF) == from_bytes
    assert extract(str(SAMPLE_PDF)) == from_bytes
    assert extract(bytearray(SAMPLE_PDF.read_bytes())) == from_bytes
    assert extract(memoryview(SAMPLE_PDF.read_bytes())) == from_bytes


def test_pages_takes_a_range_or_one_page() -> None:
    document = extract(SAMPLE_PDF, pages=(2, 4))

    assert [page.number for page in document.pages] == [2, 3, 4]
    assert document.total_pages == 101
    assert extract(SAMPLE_PDF, pages=1) == extract(SAMPLE_PDF, pages=(1, 1))


def test_a_web_page_resolves_its_links_and_images_against_the_base_url() -> None:
    document = extract(ARTICLE, base_url=BASE_URL)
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


def test_include_exclude_and_whole_page_choose_what_converts() -> None:
    excluded = extract(ARTICLE, include=["article"], exclude=[".newsletter"]).pages[0].markdown
    whole = extract(ARTICLE, base_url=BASE_URL, whole_page=True)

    assert "twice the usual rain" in excluded
    assert "newsletter" not in excluded
    assert "Copyright" not in excluded
    assert Link(url="https://news.example/weather", text="Weather") in whole.links


def test_cleaned_html_fills_each_page_html() -> None:
    html = extract(ARTICLE, cleaned_html=True).pages[0].html

    assert html is not None
    assert "<h2>What comes next</h2>" in html


def test_chunk_chars_splits_the_markdown_into_cited_chunks() -> None:
    chunks = extract(ARTICLE, chunk_chars=200).chunks

    assert len(chunks) >= 2
    assert all(isinstance(chunk, Chunk) for chunk in chunks)
    assert chunks[0].first_page == chunks[0].last_page == 1
    assert chunks[-1].headings == ("What comes next",)


def test_format_reads_csv_that_detection_would_not() -> None:
    data = b"city,rain\nLisbon,31\n"

    assert extract(data).pages[0].markdown == "city,rain\nLisbon,31"
    assert "| city | rain |" in extract(data, format="csv").pages[0].markdown
    assert extract(data, format=Format.CSV) == extract(data, format="csv")


@pytest.mark.parametrize("format", list(Format))
def test_the_library_reads_every_format_name(format: Format) -> None:
    try:
        extract(b"plain words", format=format)
    except ParserError:
        pass


def test_an_unknown_format_name_is_a_value_error() -> None:
    with pytest.raises(ValueError, match="pdf2"):
        extract(b"plain words", format="pdf2")


def test_include_takes_a_list_not_a_bare_selector() -> None:
    with pytest.raises(TypeError):
        extract(ARTICLE, include="article")


@pytest.mark.parametrize(
    ("convert", "kind"),
    [
        (lambda: extract(SAMPLE_PDF, pages=0), "invalid_page_range"),
        (lambda: extract(SAMPLE_PDF, pages=-1), "invalid_page_range"),
        (lambda: extract(SAMPLE_PDF, pages=(2, 1)), "invalid_page_range"),
        (lambda: extract(SAMPLE_PDF, pages=(1, 999)), "page_out_of_range"),
        (lambda: extract(ARTICLE, include=["a[href]"]), "invalid_selector"),
        (lambda: extract(b"{\\rtf1 " + b"{" * 5000), "too_large"),
        (lambda: extract(b"not a word document", format="docx"), "unreadable"),
    ],
)
def test_errors_say_their_kind(convert: Callable[[], Document], kind: ErrorKind) -> None:
    with pytest.raises(ParserError) as raised:
        convert()

    assert raised.value.kind == kind
    assert isinstance(raised.value, ValueError)
    assert str(raised.value)


def test_a_parser_error_survives_pickling_across_processes() -> None:
    error = ParserError("too_large", "document exceeds the size limits for safe extraction")

    copy = pickle.loads(pickle.dumps(error))

    assert (copy.kind, str(copy)) == (error.kind, str(error))
