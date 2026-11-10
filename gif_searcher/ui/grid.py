"""Keyboard-navigable grid of animated gif thumbnails."""

from PySide6.QtCore import QBuffer, QIODevice, QSize, Qt, Signal, QTimer
from PySide6.QtGui import QMovie, QPixmap
from PySide6.QtWidgets import QGridLayout, QLabel, QScrollArea, QWidget

from gif_searcher.api import GifResult

COLS = 4
CELL_W = 240
CELL_H = 180
CELL_PAD = 8


def _is_local(result: GifResult) -> bool:
    """True for a media item loaded from the cache rather than a search result."""
    return result.gif_url.startswith("file://")


class GifCell(QLabel):
    def __init__(self, result: GifResult, parent: QWidget | None = None):
        super().__init__(parent)
        self.result = result
        self._buf: QBuffer | None = None
        self._movie: QMovie | None = None
        self._selected = False
        self._deleting = False
        self.setFixedSize(CELL_W, CELL_H)
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.setText("…")
        self.set_selected(False)
        self.setToolTip(result.description)

    def set_data(self, data: bytes) -> None:
        if self.result.media_type == "webp":
            pixmap = QPixmap()
            if not pixmap.loadFromData(data):
                self.setText("Could not load image")
                return
            scale = min(
                (CELL_W - 2 * CELL_PAD) / max(1, pixmap.width()),
                (CELL_H - 2 * CELL_PAD) / max(1, pixmap.height()),
            )
            self.setPixmap(pixmap.scaled(
                int(pixmap.width() * scale),
                int(pixmap.height() * scale),
                Qt.AspectRatioMode.KeepAspectRatio,
                Qt.TransformationMode.SmoothTransformation,
            ))
            return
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
        self._selected = selected
        self._update_style()

    def set_deleting(self, deleting: bool) -> None:
        self._deleting = deleting
        self._update_style()

    def _update_style(self) -> None:
        if self._deleting:
            border = "#f38ba8"
        elif self._selected:
            border = "#89b4fa"
        else:
            border = "transparent"
        self.setStyleSheet(
            f"GifCell {{ border: 2px solid {border}; border-radius: 8px;"
            f" background: #313244; }}"
        )


class GifGrid(QScrollArea):
    copy_requested = Signal(GifResult)
    copy_once_requested = Signal(GifResult)
    copy_image_requested = Signal(GifResult)
    copy_image_once_requested = Signal(GifResult)
    search_focus_requested = Signal()
    delete_pending = Signal(GifResult)
    delete_cancelled = Signal()
    delete_requested = Signal(GifResult)
    delete_unavailable = Signal()

    DELETE_COOLDOWN_MS = 2000

    def __init__(self, parent: QWidget | None = None):
        super().__init__(parent)
        self.cells: list[GifCell] = []
        self.selected = 0
        self._delete_pending = False

        self._container = QWidget()
        self._layout = QGridLayout(self._container)
        self._layout.setSpacing(6)
        self._layout.setContentsMargins(6, 6, 6, 6)
        self.setWidget(self._container)
        self.setWidgetResizable(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.verticalScrollBar().valueChanged.connect(self._update_animations)

        self._delete_timer = QTimer(self)
        self._delete_timer.setSingleShot(True)
        self._delete_timer.timeout.connect(self._cancel_delete)

    def set_results(
        self, results: list[GifResult], fetch, selected_index: int = 0
    ) -> None:
        """Rebuild the grid. fetch(url, on_data) is the caller's async downloader;
        the grid drives its own cell population."""
        scrollbar = self.verticalScrollBar()
        old_scroll = scrollbar.value()

        for cell in self.cells:
            self._layout.removeWidget(cell)
            cell.deleteLater()
        self.cells = []
        self._append(results, fetch)
        self.selected = max(0, min(len(self.cells) - 1, selected_index))
        self._update_selection(ensure_visible=False)

        # Rebuilding the widget resets the scroll area to the top. Restore the
        # previous offset after layout has recalculated the new content size,
        # then make sure the selected cell is still in view.
        def _restore_scroll() -> None:
            scrollbar.setValue(min(old_scroll, scrollbar.maximum()))
            if self.cells:
                self.ensureWidgetVisible(self.cells[self.selected], 0, 20)

        QTimer.singleShot(0, _restore_scroll)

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

    def _update_selection(self, ensure_visible: bool = True) -> None:
        for i, cell in enumerate(self.cells):
            cell.set_selected(i == self.selected)
            cell.set_deleting(self._delete_pending and i == self.selected)
        if self.cells and ensure_visible:
            self.ensureWidgetVisible(self.cells[self.selected], 0, 20)

    def _move(self, delta: int) -> None:
        if not self.cells:
            return
        self.selected = max(0, min(len(self.cells) - 1, self.selected + delta))
        self._update_selection()

    def _enter_delete_mode(self) -> None:
        result = self.current()
        if not result:
            return
        if not _is_local(result):
            self.delete_unavailable.emit()
            return
        self._delete_pending = True
        self._delete_timer.start(self.DELETE_COOLDOWN_MS)
        self._update_selection()
        self.delete_pending.emit(result)

    def _cancel_delete(self) -> None:
        if not self._delete_pending:
            return
        self._delete_pending = False
        self._delete_timer.stop()
        self._update_selection()
        self.delete_cancelled.emit()

    def _confirm_delete(self) -> None:
        result = self.current()
        self._cancel_delete()
        if result:
            self.delete_requested.emit(result)

    def keyPressEvent(self, event) -> None:
        key = event.key()
        ctrl = event.modifiers() == Qt.KeyboardModifier.ControlModifier

        if ctrl and key == Qt.Key.Key_D:
            if self._delete_pending:
                self._confirm_delete()
            else:
                self._enter_delete_mode()
            return

        if self._delete_pending:
            self._cancel_delete()

        if (
            event.modifiers()
            == (Qt.KeyboardModifier.ControlModifier | Qt.KeyboardModifier.ShiftModifier)
            and key in (Qt.Key.Key_Return, Qt.Key.Key_Enter)
        ):
            result = self.current()
            if result:
                self.copy_image_once_requested.emit(result)
            return

        if event.modifiers() == Qt.KeyboardModifier.ShiftModifier and key in (
            Qt.Key.Key_Return, Qt.Key.Key_Enter
        ):
            result = self.current()
            if result:
                self.copy_image_requested.emit(result)
            return

        if ctrl and key in (Qt.Key.Key_Return, Qt.Key.Key_Enter):
            # Copy-once avoids creating cache entries. Cached items are already
            # on disk, so copy them like a regular Enter.
            result = self.current()
            if result:
                if _is_local(result):
                    self.copy_requested.emit(result)
                else:
                    self.copy_once_requested.emit(result)
            return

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
