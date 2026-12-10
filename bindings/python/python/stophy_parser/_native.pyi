from collections.abc import Sequence

__all__ = ["page_count", "parse"]

def parse(
    data: bytes,
    *,
    pages: tuple[int, int] | None,
    input_format: str | None,
    content_type: str | None,
    base_url: str | None,
    formats: Sequence[str],
    only_main_content: bool,
    include_tags: Sequence[str],
    exclude_tags: Sequence[str],
    chunk_chars: int | None,
) -> str: ...
def page_count(data: bytes, *, input_format: str | None) -> int: ...
