"""Clipboard helpers. Uses wl-copy (daemonizes, so clipboard survives app exit
on Wayland). Returns False when wl-copy is unavailable so the caller can warn."""

import shutil
import subprocess
from functools import cache
from pathlib import Path


@cache
def have_wl_copy() -> bool:
    return shutil.which("wl-copy") is not None


def _wl_copy(args: list[str], data: bytes | None = None) -> bool:
    if not have_wl_copy():
        return False
    try:
        subprocess.run(["wl-copy", *args], input=data, check=True)
    except (subprocess.CalledProcessError, OSError):
        return False
    return True


def copy_file(path: Path) -> bool:
    """Copy a file *reference* (not its bytes) as text/uri-list. Web apps like
    Element surface this as clipboardData.files on paste and upload the real
    animated gif — raw image/gif clipboard bytes are stripped to a PNG frame by
    the browser, so a file reference is the only way to keep the animation."""
    uri = path.as_uri() + "\r\n"
    return _wl_copy(["-t", "text/uri-list"], uri.encode())
