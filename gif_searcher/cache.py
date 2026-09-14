"""On-disk gif cache. Every copied gif is saved here, and the launch screen
shows the cache so re-picking a gif spends no Klipy API call. A JSON manifest
preserves recency order (most-recent first) plus the metadata the grid needs to
render a bare .gif (description, thumb dimensions).

Copy-once gifs (Ctrl+Enter) are the exception: they are optimized the same way
but written to COPY_ONCE_DIR instead, so they never enter the cache.
"""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from PySide6.QtCore import QUrl
from PySide6.QtGui import QImageReader

from gif_searcher.api import GifResult

CACHE_DIR = Path.home() / ".cache" / "gif-search"
MANIFEST = CACHE_DIR / "manifest.json"

# Copy-once gifs live here, deliberately outside CACHE_DIR. The file has to
# outlive the app: wl-copy stores only the uri, so whatever is pasted reads this
# path later — it can never be cleaned up on exit.
COPY_ONCE_DIR = Path(tempfile.gettempdir()) / "gif-search"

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


def _safe_name(gif_id: str) -> str:
    # Klipy ids come from a remote response, so never trust them as a filename.
    return "".join(c for c in gif_id if c.isalnum() or c in "-_") or "gif"


def _read_manifest() -> list[dict]:
    try:
        with open(MANIFEST, "rb") as f:
            data = json.load(f)
        return data if isinstance(data, list) else []
    except (FileNotFoundError, json.JSONDecodeError):
        return []


def _write_manifest(entries: list[dict]) -> None:
    # atomic write so a crash mid-write can't truncate (and wipe) the manifest
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    tmp = MANIFEST.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(entries))
    os.replace(tmp, MANIFEST)


def save(result: GifResult, data: bytes) -> None:
    """Cache the gif and bump it to the front of the manifest. Compression only
    runs on first copy. An already-cached file is left untouched so re-copying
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
    _write_manifest(entries)


def sync_manifest(on_progress=None) -> None:
    """Manifest-register cache .gifs that lack an entry, newest first."""
    entries = _read_manifest()
    known = {e.get("id") for e in entries}
    fresh = [p for p in CACHE_DIR.glob("*.gif") if p.stem not in known]
    new = []
    for i, path in enumerate(fresh):
        if on_progress:
            on_progress(i, len(fresh))
        gid = path.stem
        data = path.read_bytes()
        compressed = _compress(data)
        if compressed is not data and len(compressed) < len(data):
            path.write_bytes(compressed)
        size = QImageReader(str(path)).size()
        new.append({
            "id": gid,
            "description": gid,
            "thumb_w": size.width() if size.isValid() else 200,
            "thumb_h": size.height() if size.isValid() else 200,
            "_mtime": path.stat().st_mtime,
        })
    if not new:
        return
    new.sort(key=lambda e: e.pop("_mtime"), reverse=True)
    _write_manifest(new + entries)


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


def delete(gif_id: str) -> bool:
    """Remove a cached gif file and its manifest entry. Returns True if the file
    existed on disk."""
    path = gif_path(gif_id)
    existed = path.exists()
    if existed:
        path.unlink()
    entries = [e for e in _read_manifest() if e.get("id") != gif_id]
    _write_manifest(entries)
    return existed


def is_cached(gif_id: str) -> bool:
    """True when the gif is already on disk in the cache."""
    return gif_path(gif_id).exists()


def write_copy_once(result: GifResult, data: bytes) -> Path:
    """Optimize a gif and write it outside the cache, returning its path. Unlike
    save() this never writes a manifest entry, so the gif is not remembered on
    the launch screen."""
    COPY_ONCE_DIR.mkdir(parents=True, exist_ok=True)
    path = COPY_ONCE_DIR / f"{_safe_name(result.id)}.gif"
    path.write_bytes(_compress(data))
    return path
