# gif-search

Search for GIFs and copy the selected one to the clipboard.

## Usage

```bash
gif                  # open the search window
gif cats             # search immediately for "cats"
```

Keyboard shortcuts inside the app:

- `hjkl` or arrow keys — move selection
- `Enter` — copy the selected GIF
- `Ctrl+Enter` — copy the selected GIF without caching it
- `Shift+Enter` — copy only the first frame as a WebP image and cache it
- `Ctrl+Shift+Enter` — copy the first frame as a WebP image without caching it
- `Ctrl+D` — delete the selected cached item
- `/` — focus the search box
- `Ctrl+I` — import GIFs from disk; pictures are converted to WebP
- `Esc` — quit

## Configuration

Create `~/.config/gif-search/config.toml`:

```toml
api_key = "your-klipy-api-key"
per_page = 24
```

- `api_key` — Klipy API key. Can also be set via the `KLIPY_API_KEY` environment variable.
- `per_page` — Number of GIFs to fetch per API request. Default is `24`, minimum `1`, maximum `100`.

The grid shows 4 GIFs per row. When you scroll down to the last row of the current results, the next page is loaded automatically.
