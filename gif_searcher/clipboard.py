"""Clipboard helpers. Prefers wl-copy (daemonizes, so clipboard survives app exit
on Wayland). Returns False when wl-copy is unavailable so the caller can fall
back to QClipboard."""

import shutil
import subprocess


def have_wl_copy() -> bool:
    return shutil.which("wl-copy") is not None


def copy_text(text: str) -> bool:
    if not have_wl_copy():
        return False
    subprocess.run(["wl-copy", "--", text], check=True)
    return True


def copy_gif_data(data: bytes) -> bool:
    if not have_wl_copy():
        return False
    subprocess.run(["wl-copy", "-t", "image/gif"], input=data, check=True)
    return True
