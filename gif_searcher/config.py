import os
import tomllib
from pathlib import Path

CONFIG_PATH = Path.home() / ".config" / "gif-search" / "config.toml"


def get_api_key() -> str | None:
    """Klipy API key from KLIPY_API_KEY env var, or ~/.config/gif-search/config.toml."""
    key = os.environ.get("KLIPY_API_KEY")
    if key:
        return key
    if CONFIG_PATH.exists():
        try:
            with open(CONFIG_PATH, "rb") as f:
                return tomllib.load(f).get("api_key")
        except (tomllib.TOMLDecodeError, OSError):
            return None
    return None


NO_KEY_HELP = f"""\
No Klipy API key found.

Get one (free):
  1. Go to https://partner.klipy.com/api-keys
  2. Create an account / log in
  3. Add a platform -> copy the API key

Then either:
  export KLIPY_API_KEY=your-key
or create {CONFIG_PATH} with:
  api_key = "your-key"
"""
