"""Giphy API — pure functions, no networking. UI layer does the I/O."""

import json
from dataclasses import dataclass
from urllib.parse import urlencode

SEARCH_ENDPOINT = "https://api.giphy.com/v1/gifs/search"
DEFAULT_LIMIT = 30


@dataclass(frozen=True)
class GifResult:
    id: str
    description: str
    thumb_url: str  # small animated gif for the grid
    thumb_w: int
    thumb_h: int
    gif_url: str  # full-size gif (copied / downloaded on demand)
    share_url: str  # giphy.com page url


def build_search_url(query: str, api_key: str, limit: int = DEFAULT_LIMIT) -> str:
    params = {
        "api_key": api_key,
        "q": query,
        "limit": limit,
        "rating": "pg-13",
    }
    return f"{SEARCH_ENDPOINT}?{urlencode(params)}"


def parse_search_response(raw: bytes) -> list[GifResult]:
    data = json.loads(raw)
    results = []
    for item in data.get("data", []):
        images = item.get("images", {})
        thumb = images.get("fixed_width")  # 200px wide, animated
        full = images.get("original")
        if not thumb or not full or not thumb.get("url"):
            continue
        results.append(
            GifResult(
                id=item["id"],
                description=item.get("title", ""),
                thumb_url=thumb["url"],
                thumb_w=int(thumb["width"]),
                thumb_h=int(thumb["height"]),
                gif_url=full["url"],
                share_url=item.get("url", full["url"]),
            )
        )
    return results
