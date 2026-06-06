"""Main window: search box on top, gif grid below, hint bar at the bottom."""

from PySide6.QtCore import QTimer, QUrl, Qt
from PySide6.QtGui import QGuiApplication
from PySide6.QtNetwork import QNetworkAccessManager, QNetworkReply, QNetworkRequest
from PySide6.QtWidgets import QLabel, QLineEdit, QVBoxLayout, QWidget

from gif_searcher import clipboard
from gif_searcher.api import GifResult, build_search_url, parse_search_response
from gif_searcher.ui.grid import GifGrid

HINTS = "hjkl/arrows move · Enter copy URL · Shift+Enter copy GIF · / search · Esc quit"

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
    def __init__(self, api_key: str, initial_query: str = ""):
        super().__init__()
        self.api_key = api_key
        self.nam = QNetworkAccessManager(self)
        self._search_generation = 0  # ignores stale replies from older searches

        self.setWindowTitle("gif-search")
        self.resize(1040, 720)
        self.setStyleSheet(STYLE)

        self.search_box = QLineEdit(self)
        self.search_box.setPlaceholderText("Search gifs…")
        self.search_box.returnPressed.connect(self._on_search_submitted)

        self.grid = GifGrid(self)
        self.grid.copy_requested.connect(self._on_copy_requested)
        self.grid.search_focus_requested.connect(self._focus_search)
        self.grid.quit_requested.connect(self.close)

        self.hints = QLabel(HINTS, self)
        self.hints.setObjectName("hints")

        layout = QVBoxLayout(self)
        layout.setContentsMargins(8, 8, 8, 4)
        layout.addWidget(self.search_box)
        layout.addWidget(self.grid)
        layout.addWidget(self.hints)

        if initial_query:
            self.search_box.setText(initial_query)
            self._on_search_submitted()
        else:
            self.search_box.setFocus()

    # ----- search -----

    def _on_search_submitted(self) -> None:
        query = self.search_box.text().strip()
        if not query:
            return
        self._search_generation += 1
        generation = self._search_generation
        self._set_status(f"Searching “{query}”…")
        url = build_search_url(query, self.api_key)
        reply = self.nam.get(QNetworkRequest(QUrl(url)))
        reply.finished.connect(lambda: self._on_search_done(reply, generation))

    def _on_search_done(self, reply: QNetworkReply, generation: int) -> None:
        reply.deleteLater()
        if generation != self._search_generation:
            return
        if reply.error() != QNetworkReply.NetworkError.NoError:
            self._set_status(f"Search failed: {reply.errorString()}")
            return
        results = parse_search_response(bytes(reply.readAll().data()))
        if not results:
            self._set_status("No results.")
            return
        self._set_status(HINTS)
        cells = self.grid.set_results(results)
        self.grid.setFocus()
        for cell in cells:
            self._download(cell.result.thumb_url, generation, cell.set_data)

    def _download(self, url: str, generation: int, on_data) -> None:
        reply = self.nam.get(QNetworkRequest(QUrl(url)))

        def finished() -> None:
            reply.deleteLater()
            if generation != self._search_generation:
                return
            if reply.error() == QNetworkReply.NetworkError.NoError:
                on_data(bytes(reply.readAll().data()))

        reply.finished.connect(finished)

    # ----- copy -----

    def _on_copy_requested(self, result: GifResult, copy_file_data: bool) -> None:
        if copy_file_data:
            self._set_status("Downloading GIF…")
            self._download(result.gif_url, self._search_generation, self._copy_data)
        else:
            if not clipboard.copy_text(result.gif_url):
                QGuiApplication.clipboard().setText(result.gif_url)
            self._copied("URL copied")

    def _copy_data(self, data: bytes) -> None:
        if not clipboard.copy_gif_data(data):
            self._set_status("wl-copy not found — install wl-clipboard")
            return
        self._copied("GIF copied")

    def _copied(self, message: str) -> None:
        self._set_status(message)
        # tiny delay so the QClipboard fallback can hand off before exit
        QTimer.singleShot(150, self.close)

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
