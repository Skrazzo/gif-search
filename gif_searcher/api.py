"""Klipy API — pure functions, no networking. UI layer does the I/O."""

import json
from dataclasses import dataclass
from urllib.parse import quote, urlencode

from gif_searcher.config import DEFAULT_PER_PAGE

SEARCH_ENDPOINT = "https://api.klipy.com/api/v1/{api_key}/gifs/search"
THUMB_SIZE = "sm"  # smallest GIF preview that still looks good in the grid
FULL_SIZE = "hd"   # highest-quality GIF for copying


@dataclass(frozen=True)
class GifResult:
    id: str
    description: str
    thumb_url: str  # small animated gif for the grid
    thumb_w: int
    thumb_h: int
    gif_url: str  # full-size gif (copied / downloaded on demand)
    media_type: str = "gif"  # local cached format; search results remain GIFs


def build_search_url(
    query: str,
    api_key: str,
    per_page: int = DEFAULT_PER_PAGE,
    page: int = 1,
) -> str:
    params = {
        "q": query,
        "per_page": per_page,
        "page": page,
    }
    base = SEARCH_ENDPOINT.format(api_key=quote(api_key, safe=""))
    return f"{base}?{urlencode(params)}"


def _gif_variant(files: dict, size: str) -> dict | None:
    """Return the GIF entry for a given size bucket, or None."""
    return files.get(size, {}).get("gif")


def parse_search_response(raw: bytes) -> list[GifResult]:
    data = json.loads(raw)
    # Klipy wraps the payload in { "result": true, "data": { "data": [...] } }
    payload = data.get("data", {})
    results = []
    for item in payload.get("data", []):
        if item.get("type") != "gif":
            continue
        files = item.get("file", {})
        thumb = _gif_variant(files, THUMB_SIZE)
        full = _gif_variant(files, FULL_SIZE)
        if not thumb or not full or not thumb.get("url"):
            continue
        results.append(
            GifResult(
                id=str(item["id"]),
                description=item.get("title", ""),
                thumb_url=thumb["url"],
                thumb_w=int(thumb["width"]),
                thumb_h=int(thumb["height"]),
                gif_url=full["url"],
            )
        )
    return results
