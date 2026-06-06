"""Clipboard helpers. Prefers wl-copy (daemonizes, so clipboard survives app exit
on Wayland). Returns False when wl-copy is unavailable so the caller can fall
back to QClipboard."""

import shutil
import subprocess
from functools import cache


@cache
def have_wl_copy() -> bool:
    return shutil.which("wl-copy") is not None


def _wl_copy(args: list[str], data: bytes | None = None) -> bool:
    if not have_wl_copy():
        return False
    subprocess.run(["wl-copy", *args], input=data, check=True)
    return True


def copy_text(text: str) -> bool:
    return _wl_copy(["--", text])


def copy_gif_data(data: bytes) -> bool:
    return _wl_copy(["-t", "image/gif"], data)
