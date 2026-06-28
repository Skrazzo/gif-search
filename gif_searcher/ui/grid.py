"""Keyboard-navigable grid of animated gif thumbnails."""

from PySide6.QtCore import QBuffer, QIODevice, QSize, Qt, Signal
from PySide6.QtGui import QMovie
from PySide6.QtWidgets import QGridLayout, QLabel, QScrollArea, QWidget

from gif_searcher.api import GifResult

COLS = 4
CELL_W = 240
CELL_H = 180
CELL_PAD = 8


class GifCell(QLabel):
    def __init__(self, result: GifResult, parent: QWidget | None = None):
        super().__init__(parent)
        self.result = result
        self._buf: QBuffer | None = None
        self._movie: QMovie | None = None
        self.setFixedSize(CELL_W, CELL_H)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setText("…")
        self.set_selected(False)
        self.setToolTip(result.description)

    def set_data(self, data: bytes) -> None:
        # QMovie reads from a QIODevice; buffer must outlive the movie
        self._buf = QBuffer(self)
        self._buf.setData(data)
        self._buf.open(QIODevice.OpenModeFlag.ReadOnly)
        self._movie = QMovie(self._buf, b"gif", self)
        scale = min(
            (CELL_W - 2 * CELL_PAD) / self.result.thumb_w,
            (CELL_H - 2 * CELL_PAD) / self.result.thumb_h,
        )
        self._movie.setScaledSize(
            QSize(int(self.result.thumb_w * scale), int(self.result.thumb_h * scale))
        )
        self.setMovie(self._movie)
        self._movie.start()
        self.set_animated(not self.visibleRegion().isEmpty())

    def set_animated(self, animated: bool) -> None:
        # off-screen cells pause their movie — 30 live gif decoders is real CPU
        if self._movie:
            self._movie.setPaused(not animated)

    def set_selected(self, selected: bool) -> None:
        border = "#89b4fa" if selected else "transparent"
        self.setStyleSheet(
            f"GifCell {{ border: 2px solid {border}; border-radius: 8px;"
            f" background: #313244; }}"
        )


class GifGrid(QScrollArea):
    copy_requested = Signal(GifResult)
    search_focus_requested = Signal()

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.cells: list[GifCell] = []
        self.selected = 0

        self._container = QWidget()
        self._layout = QGridLayout(self._container)
        self._layout.setSpacing(6)
        self._layout.setContentsMargins(6, 6, 6, 6)
        self.setWidget(self._container)
        self.setWidgetResizable(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.verticalScrollBar().valueChanged.connect(self._update_animations)

    def set_results(self, results: list[GifResult], fetch) -> None:
        """Rebuild the grid. fetch(url, on_data) is the caller's async downloader;
        the grid drives its own cell population."""
        for cell in self.cells:
            self._layout.removeWidget(cell)
            cell.deleteLater()
        self.cells = []
        self._append(results, fetch)
        self.selected = 0
        self._update_selection()

    def append_results(self, results: list[GifResult], fetch) -> None:
        """Add more results at the end of the grid without clearing it."""
        had_cells = bool(self.cells)
        self._append(results, fetch)
        if not had_cells:
            self.selected = 0
            self._update_selection()

    def _append(self, results: list[GifResult], fetch) -> None:
        start = len(self.cells)
        for i, result in enumerate(results):
            cell = GifCell(result)
            index = start + i
            self._layout.addWidget(cell, index // COLS, index % COLS)
            self.cells.append(cell)
            fetch(result.thumb_url, cell.set_data)

    def is_last_row_visible(self) -> bool:
        """True when any cell in the bottom row is currently on screen."""
        if not self.cells:
            return False
        last_row = (len(self.cells) - 1) // COLS
        for i in range(last_row * COLS, len(self.cells)):
            if not self.cells[i].visibleRegion().isEmpty():
                return True
        return False

    def current(self) -> GifResult | None:
        if not self.cells:
            return None
        return self.cells[self.selected].result

    def _update_animations(self) -> None:
        for cell in self.cells:
            cell.set_animated(not cell.visibleRegion().isEmpty())

    def _update_selection(self) -> None:
        for i, cell in enumerate(self.cells):
            cell.set_selected(i == self.selected)
        if self.cells:
            self.ensureWidgetVisible(self.cells[self.selected], 0, 20)

    def _move(self, delta: int) -> None:
        if not self.cells:
            return
        self.selected = max(0, min(len(self.cells) - 1, self.selected + delta))
        self._update_selection()

    def keyPressEvent(self, event) -> None:
        key = event.key()
        if key in (Qt.Key.Key_H, Qt.Key.Key_Left):
            self._move(-1)
        elif key in (Qt.Key.Key_L, Qt.Key.Key_Right):
            self._move(1)
        elif key in (Qt.Key.Key_J, Qt.Key.Key_Down):
            self._move(COLS)
        elif key in (Qt.Key.Key_K, Qt.Key.Key_Up):
            self._move(-COLS)
        elif key in (Qt.Key.Key_Return, Qt.Key.Key_Enter):
            result = self.current()
            if result:
                self.copy_requested.emit(result)
        elif key == Qt.Key.Key_Slash:
            self.search_focus_requested.emit()
        else:
            # Escape included: propagates to the window, which owns quit
            super().keyPressEvent(event)
