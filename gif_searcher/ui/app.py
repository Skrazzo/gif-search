"""Main window: search box on top, gif grid below, hint bar at the bottom."""

from PySide6.QtCore import QProcess, QTimer, QUrl, Qt
from PySide6.QtGui import QKeySequence, QShortcut
from PySide6.QtNetwork import QNetworkAccessManager, QNetworkReply, QNetworkRequest
from PySide6.QtWidgets import QApplication, QLabel, QLineEdit, QVBoxLayout, QWidget

from gif_searcher import cache, clipboard
from gif_searcher.api import GifResult, build_search_url, parse_search_response
from gif_searcher.ui.grid import GifGrid

HINTS = (
    "hjkl/arrows move · Enter GIF · Ctrl+Enter GIF once · Shift+Enter image · "
    "Ctrl+Shift+Enter image once\n"
    "Ctrl+D delete · / search · Ctrl+I import · Esc quit"
)

STYLE = """
QWidget { background: #1e1e2e; color: #cdd6f4; font-size: 14px; }
QLineEdit {
    background: #313244; border: none; border-radius: 6px;
    padding: 8px 12px; font-size: 16px; color: #cdd6f4;
}
QScrollArea { border: none; }
QLabel#hints { color: #6c7086; font-size: 12px; padding: 4px; }
"""


class GifSearchApp(QWidget):
    def __init__(self, api_key: str, per_page: int, initial_query: str = ""):
        super().__init__()
        self.api_key = api_key
        self.per_page = per_page
        self.nam = QNetworkAccessManager(self)
        self._search_generation = 0  # ignores stale replies from older searches

        # pagination state
        self._current_query: str = ""
        self._current_page: int = 1
        self._has_more: bool = True
        self._loading: bool = False

        self.setWindowTitle("gif-search")
        self.resize(1040, 720)
        self.setStyleSheet(STYLE)

        self.search_box = QLineEdit(self)
        self.search_box.setPlaceholderText("Search gifs…")
        self.search_box.returnPressed.connect(self._on_search_submitted)

        self.grid = GifGrid(self)
        self.grid.copy_requested.connect(self._on_copy_requested)
        self.grid.copy_once_requested.connect(self._on_copy_once_requested)
        self.grid.copy_image_requested.connect(self._on_copy_image_requested)
        self.grid.copy_image_once_requested.connect(self._on_copy_image_once_requested)
        self.grid.search_focus_requested.connect(self._focus_search)
        self.grid.delete_pending.connect(self._on_delete_pending)
        self.grid.delete_cancelled.connect(self._on_delete_cancelled)
        self.grid.delete_requested.connect(self._on_delete_requested)
        self.grid.delete_unavailable.connect(self._on_delete_unavailable)
        self.grid.verticalScrollBar().valueChanged.connect(self._on_scroll)

        self.hints = QLabel(HINTS, self)
        self.hints.setObjectName("hints")

        self._import_proc: QProcess | None = None
        QShortcut(QKeySequence("Ctrl+I"), self, self._open_import)

        layout = QVBoxLayout(self)
        layout.setContentsMargins(8, 8, 8, 4)
        layout.addWidget(self.search_box)
        layout.addWidget(self.grid)
        layout.addWidget(self.hints)

        if initial_query:
            self.search_box.setText(initial_query)
            self._on_search_submitted()
        else:
            self._show_cached()

    def _show_cached(self, select_index: int = 0) -> None:
        results = cache.load_cached()
        self._current_query = ""
        self._current_page = 1
        self._has_more = False
        self._loading = False
        if not results:
            self.grid.set_results([], self._fetch)
            self.search_box.setFocus()
            self._set_status(HINTS)
            return
        self.grid.set_results(results, self._fetch, selected_index=select_index)
        self.grid.setFocus()
        self._set_status(HINTS)

    # ----- search -----

    def _on_search_submitted(self) -> None:
        query = self.search_box.text().strip()
        if not query:
            return
        self._search_generation += 1
        self._current_query = query
        self._current_page = 1
        self._has_more = True
        self._loading = False
        self._load_page(1)

    def _load_page(self, page: int) -> None:
        if self._loading:
            return
        self._loading = True
        self._current_page = page
        if page == 1:
            self._set_status(f"Searching “{self._current_query}”…")
        else:
            self._set_status("Loading more gifs…")
        url = build_search_url(
            self._current_query, self.api_key, per_page=self.per_page, page=page
        )
        req = QNetworkRequest(QUrl(url))
        req.setHeader(QNetworkRequest.UserAgentHeader, "gif-search/0.1.0")
        reply = self.nam.get(req)
        generation = self._search_generation
        reply.finished.connect(lambda: self._on_page_done(reply, generation, page))

    def _on_page_done(self, reply: QNetworkReply, generation: int, page: int) -> None:
        reply.deleteLater()
        self._loading = False
        if generation != self._search_generation:
            return
        if reply.error() != QNetworkReply.NetworkError.NoError:
            self._set_status(f"Search failed: {reply.errorString()}")
            return
        results = parse_search_response(bytes(reply.readAll().data()))
        if not results:
            if page == 1:
                self._set_status("No results.")
            else:
                self._has_more = False
                self._set_status(HINTS)
            return

        if page == 1:
            self.grid.set_results(results, self._fetch)
            self.grid.setFocus()
        else:
            self.grid.append_results(results, self._fetch)

        self._has_more = len(results) >= self.per_page
        self._set_status(HINTS)
        # Defer so the layout has a chance to figure out visibility before
        # deciding whether the newly added last row is already on screen.
        QTimer.singleShot(0, self._maybe_load_more)

    def _on_scroll(self) -> None:
        self._maybe_load_more()

    def _maybe_load_more(self) -> None:
        if self._loading or not self._has_more:
            return
        if self.grid.is_last_row_visible():
            self._load_page(self._current_page + 1)

    def _fetch(self, url: str, on_data) -> None:
        """Async download for the grid. Serves both Giphy urls and cached file://
        urls; tagged with the live generation so stale searches are dropped."""
        self._download(url, self._search_generation, on_data)

    def _download(self, url: str, generation: int, on_data, on_error=None) -> None:
        req = QNetworkRequest(QUrl(url))
        req.setHeader(QNetworkRequest.UserAgentHeader, "gif-search/0.1.0")
        reply = self.nam.get(req)

        def finished() -> None:
            reply.deleteLater()
            if generation != self._search_generation:
                return
            if reply.error() == QNetworkReply.NetworkError.NoError:
                on_data(bytes(reply.readAll().data()))
            elif on_error is not None:
                on_error(reply.errorString())

        reply.finished.connect(finished)

    # ----- copy -----

    def _on_copy_requested(self, result: GifResult) -> None:
        if result.gif_url.startswith("file://") or cache.is_cached(result.id, "gif"):
            path = cache.media_path(result.id, result.media_type)
            cache.save(result, path.read_bytes(), result.media_type)
            self._copy_cached(path, "Image" if result.media_type == "webp" else "GIF")
            return
        self._set_status("Copying GIF…")
        self._download(
            result.gif_url,
            self._search_generation,
            lambda data: self._save_and_copy(result, data),
            on_error=lambda err: self._set_status(f"Copy failed: {err}"),
        )

    def _save_and_copy(self, result: GifResult, data: bytes) -> None:
        # Persist to cache and bump the GIF to the front of the manifest.
        cache.save(result, data)
        if not clipboard.copy_file(cache.gif_path(result.id)):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied("GIF copied")

    def _on_copy_once_requested(self, result: GifResult) -> None:
        # already on disk: there is nothing left to avoid saving, so Ctrl+Enter
        # behaves exactly like Enter
        if result.gif_url.startswith("file://") or cache.is_cached(result.id, "gif"):
            self._on_copy_requested(result)
            return
        self._set_status("Copying GIF…")
        self._download(
            result.gif_url,
            self._search_generation,
            lambda data: self._copy_once(result, data),
            on_error=lambda err: self._set_status(f"Copy failed: {err}"),
        )

    def _copy_once(self, result: GifResult, data: bytes) -> None:
        # optimized like a cached gif, but written outside the cache: no file in
        # CACHE_DIR and no manifest entry, so the launch screen never shows it
        if not clipboard.copy_file(cache.write_copy_once(result, data)):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied("GIF copied · not saved")

    # ----- first-frame image copy -----

    def _on_copy_image_requested(self, result: GifResult) -> None:
        if cache.is_cached(result.id, "webp"):
            path = cache.webp_path(result.id)
            cache.save(result, path.read_bytes(), "webp")
            self._copy_cached(path, "Image")
            return
        self._set_status("Creating image…")
        self._download(
            result.gif_url,
            self._search_generation,
            lambda data: self._save_first_frame_and_copy(result, data),
            on_error=lambda err: self._set_status(f"Image copy failed: {err}"),
        )

    def _save_first_frame_and_copy(self, result: GifResult, data: bytes) -> None:
        try:
            webp = cache.first_frame_webp(data)
        except ValueError as exc:
            self._set_status(f"Image conversion failed: {exc}")
            return
        cache.save(result, webp, "webp")
        if not clipboard.copy_file(cache.webp_path(result.id)):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied("Image copied")

    def _on_copy_image_once_requested(self, result: GifResult) -> None:
        if cache.is_cached(result.id, "webp"):
            path = cache.webp_path(result.id)
            cache.save(result, path.read_bytes(), "webp")
            self._copy_cached(path, "Image")
            return
        self._set_status("Creating image…")
        self._download(
            result.gif_url,
            self._search_generation,
            lambda data: self._copy_first_frame_once(result, data),
            on_error=lambda err: self._set_status(f"Image copy failed: {err}"),
        )

    def _copy_first_frame_once(self, result: GifResult, data: bytes) -> None:
        try:
            webp = cache.first_frame_webp(data)
        except ValueError as exc:
            self._set_status(f"Image conversion failed: {exc}")
            return
        if not clipboard.copy_file(cache.write_copy_once(result, webp, "webp")):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied("Image copied · not saved")

    def _copy_cached(self, path, label: str) -> None:
        if not clipboard.copy_file(path):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied(f"{label} copied")

    def _copied(self, message: str) -> None:
        self._set_status(message)
        # tiny delay so the QClipboard fallback can hand off before exit
        QTimer.singleShot(150, self.close)

    # ----- delete -----

    def _on_delete_pending(self, _result: GifResult) -> None:
        self._set_status("Ctrl+D again to delete · any other key cancels")

    def _on_delete_cancelled(self) -> None:
        self._set_status(HINTS)

    def _on_delete_requested(self, result: GifResult) -> None:
        previous_index = self.grid.selected
        cache.delete(result.id, result.media_type)
        self._set_status("Cached item deleted")
        self._show_cached(select_index=previous_index)

    def _on_delete_unavailable(self) -> None:
        self._set_status("Can only delete cached items")
        QTimer.singleShot(1500, lambda: self._set_status(HINTS))

    # ----- import -----

    def _open_import(self) -> None:
        if self._import_proc is not None:  # one import window at a time
            return
        cache.CACHE_DIR.mkdir(parents=True, exist_ok=True)
        d = str(cache.CACHE_DIR)
        self._import_proc = QProcess(self)
        self._import_proc.finished.connect(self._on_import_done)
        self._import_proc.errorOccurred.connect(self._on_import_error)
        self._import_proc.start("kitty", ["-d", d, "yazi", d])
        self._set_status("Import window open. Close it when done.")

    def _on_import_done(self) -> None:
        self._import_proc = None
        cache.sync_manifest(self._import_progress)
        self._show_cached()

    def _import_progress(self, done: int, total: int) -> None:
        self._set_status(f"Processing imported gifs… {done + 1}/{total}")
        # blocking compress loop owns the thread; force the repaint
        QApplication.processEvents()

    def _on_import_error(self, _err) -> None:
        self._import_proc = None
        self._set_status("Could not launch kitty. Is it installed?")

    # ----- misc -----

    def _focus_search(self) -> None:
        self.search_box.setFocus()
        self.search_box.selectAll()

    def _set_status(self, text: str) -> None:
        self.hints.setText(text)

    def keyPressEvent(self, event) -> None:
        if event.key() == Qt.Key.Key_Escape:
            self.close()
        else:
            super().keyPressEvent(event)
