from collections.abc import Sequence

__all__ = ["page_count", "page_images", "page_links", "parse"]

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
    images: str,
    max_output_bytes: int | None,
    attributes: Sequence[tuple[str, str]],
) -> str: ...
def page_links(data: bytes, *, base_url: str | None) -> list[str]: ...
def page_images(data: bytes, *, base_url: str | None) -> list[str]: ...


def page_count(data: bytes, *, input_format: str | None) -> int: ...
