"""On-disk gif cache. Every copied gif is saved here, and the launch screen
shows the cache so re-picking a gif spends no Giphy API call. A JSON manifest
preserves recency order (most-recent first) plus the metadata the grid needs to
render a bare .gif (description, thumb dimensions)."""

import json
import os
import shutil
import subprocess
from pathlib import Path

from PySide6.QtCore import QUrl

from gif_searcher.api import GifResult

CACHE_DIR = Path.home() / ".cache" / "gif-search"
MANIFEST = CACHE_DIR / "manifest.json"

# Gifs over this size get re-encoded (ImageMagick): capped width + reduced
# palette. Small gifs are saved untouched.
COMPRESS_THRESHOLD = 500 * 1024
MAX_WIDTH = 380
COLORS = 128


def _compress(data: bytes) -> bytes:
    """Shrink a large gif via ImageMagick. Falls back to the original bytes if
    magick is missing, errors, or somehow produces a bigger/empty file."""
    if len(data) <= COMPRESS_THRESHOLD or shutil.which("magick") is None:
        return data
    try:
        out = subprocess.run(
            # -coalesce before -resize is required for animated gifs;
            # 380x> only shrinks wider gifs, never upscales.
            ["magick", "gif:-", "-coalesce", "-resize", f"{MAX_WIDTH}x>",
             "-dither", "None", "-colors", str(COLORS), "-fuzz", "5%",
             "-layers", "Optimize", "gif:-"],
            input=data, capture_output=True, check=True, timeout=15,
        ).stdout
    except (subprocess.CalledProcessError, OSError, subprocess.TimeoutExpired):
        return data
    return out if out and len(out) < len(data) else data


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
    """Cache the gif and bump it to the front of the manifest. Compression only
    runs on first copy — an already-cached file is left untouched so re-copying
    never re-degrades it."""
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    path = gif_path(result.id)
    if not path.exists():
        path.write_bytes(_compress(data))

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
    # atomic write so a crash mid-write can't truncate (and wipe) the manifest
    tmp = MANIFEST.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(entries))
    os.replace(tmp, MANIFEST)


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
