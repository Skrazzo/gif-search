"""On-disk media cache. Copied GIFs and first-frame WebPs are saved here, and
the launch screen shows cached items so re-picking one spends no Klipy API call.
A JSON manifest preserves recency order and the metadata needed by the grid.

Copy-once files are written to COPY_ONCE_DIR instead, so they never enter the
cache.
"""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from PySide6.QtCore import QBuffer, QIODevice, QUrl
from PySide6.QtGui import QImageReader, QImageWriter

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
    return CACHE_DIR / f"{_cache_stem(gif_id)}.gif"


def webp_path(gif_id: str) -> Path:
    return CACHE_DIR / f"{_cache_stem(gif_id)}.webp"


def media_path(gif_id: str, media_type: str = "gif") -> Path:
    if media_type == "gif":
        return gif_path(gif_id)
    if media_type == "webp":
        return webp_path(gif_id)
    raise ValueError(f"Unsupported cached media type: {media_type}")


def _safe_name(gif_id: str) -> str:
    # Klipy ids come from a remote response, so never trust them as a filename.
    return "".join(c for c in gif_id if c.isalnum() or c in "-_") or "gif"


def _cache_stem(gif_id: str) -> str:
    # Imported filenames may contain spaces and punctuation; preserve those
    # basename characters while preventing remote IDs from escaping CACHE_DIR.
    if gif_id not in {".", ".."} and Path(gif_id).name == gif_id:
        return gif_id
    return _safe_name(gif_id)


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


def first_frame_webp(data: bytes, quality: int = 82) -> bytes:
    """Decode an image's first frame and encode it as a lossy WebP image."""
    source = QBuffer()
    source.setData(data)
    source.open(QIODevice.OpenModeFlag.ReadOnly)
    reader = QImageReader(source)
    reader.setDecideFormatFromContent(True)
    frame = reader.read()
    if frame.isNull():
        raise ValueError(f"Could not decode image first frame: {reader.errorString()}")

    target = QBuffer()
    target.open(QIODevice.OpenModeFlag.ReadWrite)
    writer = QImageWriter(target, b"webp")
    writer.setQuality(quality)
    if not writer.write(frame):
        raise ValueError(f"Could not encode WebP image: {writer.errorString()}")
    encoded = bytes(target.data().data())
    if not encoded:
        raise ValueError("WebP encoder produced an empty image")
    return encoded


def save(result: GifResult, data: bytes, media_type: str = "gif") -> None:
    """Cache a GIF or WebP variant and bump that variant to the front.

    GIF compression only runs on first copy. An already-cached file is left
    untouched so re-copying never re-degrades it. WebP data is already encoded.
    """
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    path = media_path(result.id, media_type)
    if not path.exists():
        path.write_bytes(_compress(data) if media_type == "gif" else data)

    thumb_w, thumb_h = result.thumb_w, result.thumb_h
    if media_type == "webp":
        image_buffer = QBuffer()
        image_buffer.setData(path.read_bytes())
        image_buffer.open(QIODevice.OpenModeFlag.ReadOnly)
        image_size = QImageReader(image_buffer).size()
        if image_size.isValid():
            thumb_w, thumb_h = image_size.width(), image_size.height()

    entries = [
        e for e in _read_manifest()
        if (e.get("id"), e.get("media_type", "gif")) != (result.id, media_type)
    ]
    entries.insert(
        0,
        {
            "id": result.id,
            "description": result.description,
            "thumb_w": thumb_w,
            "thumb_h": thumb_h,
            "media_type": media_type,
        },
    )
    _write_manifest(entries)


def sync_manifest(on_progress=None) -> None:
    """Manifest-register cache media, converting imported pictures to WebP."""
    entries = _read_manifest()
    known = {(e.get("id"), e.get("media_type", "gif")) for e in entries}
    fresh = [
        p for p in (*CACHE_DIR.glob("*.gif"), *CACHE_DIR.glob("*.webp"))
        if (p.stem, p.suffix[1:].lower()) not in known
    ]
    pictures = sorted(
        (p for p in CACHE_DIR.iterdir()
         if p.is_file() and p.suffix.lower() not in {".gif", ".webp", ".json"}),
        key=lambda p: p.name,
    )
    new = []
    for i, path in enumerate(fresh):
        if on_progress:
            on_progress(i, len(fresh))
        gid = path.stem
        media_type = path.suffix[1:].lower()
        if media_type == "gif":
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
            "media_type": media_type,
            "_mtime": path.stat().st_mtime,
        })
    for i, path in enumerate(pictures):
        if on_progress:
            on_progress(len(fresh) + i, len(fresh) + len(pictures))
        gid = path.stem
        try:
            mtime = path.stat().st_mtime
            encoded = first_frame_webp(path.read_bytes())
            target = webp_path(gid)
            target.write_bytes(encoded)
        except (OSError, ValueError):
            continue
        path.unlink()
        size = QImageReader(str(target)).size()
        new.append({
            "id": gid,
            "description": gid,
            "thumb_w": size.width() if size.isValid() else 200,
            "thumb_h": size.height() if size.isValid() else 200,
            "media_type": "webp",
            "_mtime": mtime,
        })
    if not new:
        return
    new.sort(key=lambda e: e.pop("_mtime"), reverse=True)
    _write_manifest(new + entries)


def load_cached() -> list[GifResult]:
    """Cached media as GifResults, most-recent first. Both urls point at the
    local file (file://), so the UI downloader serves them unchanged."""
    results = []
    for e in _read_manifest():
        media_type = e.get("media_type", "gif")
        path = media_path(e.get("id", ""), media_type)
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
                media_type=media_type,
            )
        )
    return results


def delete(gif_id: str, media_type: str = "gif") -> bool:
    """Remove one cached media variant and its manifest entry."""
    path = media_path(gif_id, media_type)
    existed = path.exists()
    if existed:
        path.unlink()
    entries = [
        e for e in _read_manifest()
        if (e.get("id"), e.get("media_type", "gif")) != (gif_id, media_type)
    ]
    _write_manifest(entries)
    return existed


def is_cached(gif_id: str, media_type: str = "gif") -> bool:
    """True when this media variant is already on disk in the cache."""
    return media_path(gif_id, media_type).exists()


def write_copy_once(
    result: GifResult, data: bytes, media_type: str = "gif"
) -> Path:
    """Write a copy-once GIF or WebP outside the cache."""
    if media_type not in {"gif", "webp"}:
        raise ValueError(f"Unsupported media type: {media_type}")
    COPY_ONCE_DIR.mkdir(parents=True, exist_ok=True)
    path = COPY_ONCE_DIR / f"{_safe_name(result.id)}.{media_type}"
    path.write_bytes(_compress(data) if media_type == "gif" else data)
    return path
