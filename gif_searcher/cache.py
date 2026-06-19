"""On-disk gif cache. Every copied gif is saved here, and the launch screen
shows the cache so re-picking a gif spends no Giphy API call. A JSON manifest
preserves recency order (most-recent first) plus the metadata the grid needs to
render a bare .gif (description, thumb dimensions)."""

import json
from pathlib import Path

from PySide6.QtCore import QUrl

from gif_searcher.api import GifResult

CACHE_DIR = Path.home() / ".cache" / "gif-search"
MANIFEST = CACHE_DIR / "manifest.json"


def gif_path(gif_id: str) -> Path:
    # Giphy ids are filename-safe alphanumerics
    return CACHE_DIR / f"{gif_id}.gif"


def _read_manifest() -> list[dict]:
    try:
        with open(MANIFEST, "rb") as f:
            data = json.load(f)
        return data if isinstance(data, list) else []
    except (FileNotFoundError, json.JSONDecodeError):
        return []


def save(result: GifResult, data: bytes) -> None:
    """Write gif bytes to disk and bump it to the front of the manifest.
    Idempotent: re-copying a cached gif rewrites the same file and moves it first."""
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    gif_path(result.id).write_bytes(data)

    entries = [e for e in _read_manifest() if e.get("id") != result.id]
    entries.insert(
        0,
        {
            "id": result.id,
            "description": result.description,
            "thumb_w": result.thumb_w,
            "thumb_h": result.thumb_h,
        },
    )
    MANIFEST.write_text(json.dumps(entries))


def load_cached() -> list[GifResult]:
    """Cached gifs as GifResults, most-recent first. Both urls point at the local
    file (file://), so the UI's network downloader serves them unchanged."""
    results = []
    for e in _read_manifest():
        path = gif_path(e.get("id", ""))
        if not path.exists():
            continue
        local_url = QUrl.fromLocalFile(str(path)).toString()
        results.append(
            GifResult(
                id=e["id"],
                description=e.get("description", ""),
                thumb_url=local_url,
                thumb_w=int(e.get("thumb_w", 200)),
                thumb_h=int(e.get("thumb_h", 200)),
                gif_url=local_url,
            )
        )
    return results
