from collections.abc import Sequence

__all__ = ["extract"]

def extract(
    data: bytes,
    *,
    pages: tuple[int, int] | None,
    format: str | None,
    base_url: str | None,
    whole_page: bool,
    include: Sequence[str],
    exclude: Sequence[str],
    cleaned_html: bool,
    chunk_chars: int | None,
) -> str: ...
