import base64
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from gif_searcher import cache
from gif_searcher.api import GifResult


GIF = base64.b64decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7")


class FirstFrameTests(unittest.TestCase):
    def test_first_frame_is_encoded_as_webp(self):
        result = cache.first_frame_webp(GIF)

        self.assertTrue(result.startswith(b"RIFF"))
        self.assertEqual(result[8:12], b"WEBP")

    def test_invalid_gif_raises_value_error(self):
        with self.assertRaises(ValueError):
            cache.first_frame_webp(b"not a gif")


class MediaCacheTests(unittest.TestCase):
    def setUp(self):
        self.tempdir = tempfile.TemporaryDirectory()
        root = Path(self.tempdir.name)
        self.cache_dir = root / "cache"
        self.copy_once_dir = root / "copy-once"
        self.patches = [
            patch.object(cache, "CACHE_DIR", self.cache_dir),
            patch.object(cache, "MANIFEST", self.cache_dir / "manifest.json"),
            patch.object(cache, "COPY_ONCE_DIR", self.copy_once_dir),
        ]
        for patcher in self.patches:
            patcher.start()
        self.addCleanup(self.tempdir.cleanup)
        self.addCleanup(lambda: [patcher.stop() for patcher in reversed(self.patches)])
        self.result = GifResult(
            id="same-id", description="test", thumb_url="https://example.test/thumb.gif",
            thumb_w=1, thumb_h=1, gif_url="https://example.test/full.gif",
        )

    def test_gif_and_webp_are_independent_cache_entries(self):
        webp = cache.first_frame_webp(GIF)
        cache.save(self.result, GIF)
        cache.save(self.result, webp, "webp")

        entries = cache.load_cached()
        self.assertEqual([entry.media_type for entry in entries], ["webp", "gif"])
        self.assertEqual(cache.webp_path("same-id").read_bytes(), webp)
        self.assertTrue(cache.gif_path("same-id").exists())

        self.assertTrue(cache.delete("same-id", "webp"))
        remaining = cache.load_cached()
        self.assertEqual([entry.media_type for entry in remaining], ["gif"])

    def test_copy_once_webp_stays_outside_cache_and_is_not_compressed(self):
        webp = cache.first_frame_webp(GIF)
        with patch.object(cache, "_compress", side_effect=AssertionError("compressed")):
            path = cache.write_copy_once(self.result, webp, "webp")

        self.assertEqual(path.suffix, ".webp")
        self.assertEqual(path.read_bytes(), webp)
        self.assertFalse(self.cache_dir.exists())

    def test_imported_filename_with_spaces_remains_loadable(self):
        self.cache_dir.mkdir()
        imported = self.cache_dir / "my imported.gif"
        imported.write_bytes(GIF)

        cache.sync_manifest()

        entries = cache.load_cached()
        self.assertEqual(len(entries), 1)
        self.assertEqual(entries[0].id, "my imported")
        self.assertEqual(cache.gif_path(entries[0].id), imported)


if __name__ == "__main__":
    unittest.main()
