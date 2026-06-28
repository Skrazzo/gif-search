import os
import tomllib
from dataclasses import dataclass
from pathlib import Path

CONFIG_PATH = Path.home() / ".config" / "gif-search" / "config.toml"
DEFAULT_PER_PAGE = 24
MIN_PER_PAGE = 1
MAX_PER_PAGE = 100


@dataclass
class Config:
    api_key: str | None = None
    per_page: int = DEFAULT_PER_PAGE


def load_config() -> Config:
    """Load config from KLIPY_API_KEY env var and ~/.config/gif-search/config.toml."""
    api_key = os.environ.get("KLIPY_API_KEY")
    per_page = DEFAULT_PER_PAGE

    if CONFIG_PATH.exists():
        try:
            with open(CONFIG_PATH, "rb") as f:
                data = tomllib.load(f)
            if api_key is None:
                api_key = data.get("api_key")
            raw_per_page = data.get("per_page")
            if isinstance(raw_per_page, int):
                per_page = max(MIN_PER_PAGE, min(MAX_PER_PAGE, raw_per_page))
        except (tomllib.TOMLDecodeError, OSError):
            pass

    return Config(api_key=api_key, per_page=per_page)


def get_api_key() -> str | None:
    """Klipy API key from KLIPY_API_KEY env var, or ~/.config/gif-search/config.toml."""
    return load_config().api_key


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
  per_page = {DEFAULT_PER_PAGE}
"""
