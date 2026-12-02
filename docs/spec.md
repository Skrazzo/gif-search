# gif-search — Rust rewrite spec

Source of truth for the Rust rewrite. The original Python/PySide6 app lives in the main
`gif-search` worktree and is the behavioural reference unless a section below says the
rewrite should change it.

## Scope

<!-- What the app is, who it is for, what "done" means. -->

## Features to port

Scanned from the original Python app (`gif_searcher/`). Nothing here is decided yet — mark
each item as port as-is, adjust, or upgrade, and delete anything that should not survive.

### CLI and startup

- [ ] `gif` command, with an optional free-text query that searches immediately on launch (`gif cats`) — `main.py`
- [ ] `-v/--version` prints the packaged version — `main.py`
- [ ] Missing API key prints setup help (get a free Klipy key, env var or config file) and exits 1 — `config.py`, `main.py`
- [ ] No query at launch shows the cached-items screen instead of an empty grid — `ui/app.py`

### Configuration

- [ ] Config file at `~/.config/gif-search/config.toml` — `config.py`
- [ ] `api_key` setting; `KLIPY_API_KEY` environment variable takes precedence — `config.py`
- [ ] `per_page` setting, default 24, clamped to 1–100 — `config.py`
- [ ] Malformed or unreadable config is silently ignored and defaults are used — `config.py`
- [ ] Help text explains where to obtain a Klipy API key — `config.py`

### Klipy API

- [ ] Search request to `https://api.klipy.com/api/v1/{api_key}/gifs/search` with `q`, `per_page`, `page` — `api.py`
- [ ] Send a `gif-search/<version>` User-Agent — `ui/app.py`
- [ ] Parse Klipy's nested `data.data` payload; keep only `type == "gif"` items — `api.py`
- [ ] Per result: id, title/description, small (`sm`) GIF thumb with dimensions, high-quality (`hd`) GIF — `api.py`
- [ ] Skip results missing a thumb or full-size URL instead of failing the page — `api.py`
- [ ] Empty first page shows "No results"; empty later page stops pagination — `ui/app.py`

### Window, layout, and theme

- [ ] Single window titled `gif-search`, default size 1040×720 — `ui/app.py`
- [ ] Search box on top, 4-column results grid in the middle, hint/status bar at the bottom — `ui/app.py`
- [ ] Dark theme with the existing palette (background `#1e1e2e`, text `#cdd6f4`, selection `#89b4fa`, delete `#f38ba8`, hints `#6c7086`) — `ui/app.py`, `ui/grid.py`
- [ ] Static two-line keyboard hint bar that doubles as the status line — `ui/app.py`

### Search and pagination

- [ ] Enter in the search box starts a new search at page 1 — `ui/app.py`
- [ ] Blank query is ignored — `ui/app.py`
- [ ] Stale responses from an earlier search are discarded (generation counter) — `ui/app.py`
- [ ] Network errors show `Search failed: …` in the status bar — `ui/app.py`
- [ ] Reaching the bottom row auto-loads the next page (infinite scroll) — `ui/app.py`
- [ ] `has_more` heuristic: a full page implies another page may exist — `ui/app.py`
- [ ] Only one page request in flight at a time — `ui/app.py`
- [ ] Status shows `Searching “…”…` / `Loading more gifs…` while loading — `ui/app.py`
- [ ] New search replaces the grid; later pages append without clearing it — `ui/app.py`, `ui/grid.py`

### Results grid

- [ ] 4 columns, 240×180 cells, 8 px inner padding, 6 px gutters — `ui/grid.py`
- [ ] Animated GIF thumbnails, scaled to fit the cell preserving aspect ratio — `ui/grid.py`
- [ ] Off-screen cells pause their animation to save CPU; scrolling resumes them — `ui/grid.py`
- [ ] Selected cell gets a 2 px accent border; deleting cell gets a red border — `ui/grid.py`
- [ ] Selection moves with `h`/`j`/`k`/`l` and arrow keys, clamped to the results — `ui/grid.py`
- [ ] Selected cell is kept scrolled into view — `ui/grid.py`
- [ ] Grid rebuild preserves the previous scroll offset where possible — `ui/grid.py`
- [ ] `hjkl`/arrows do not hijack typing while the search box has focus — `ui/grid.py`, `ui/app.py`
- [ ] Hover tooltip shows the GIF description — `ui/grid.py`

### Copy actions

- [ ] Enter: download the full GIF, save it to the cache, copy it — `ui/app.py`
- [ ] Ctrl+Enter: copy the GIF without adding it to the cache — `ui/app.py`
- [ ] Shift+Enter: decode the first frame, encode it as lossy WebP (quality 82), cache, copy — `ui/app.py`, `cache.py`
- [ ] Ctrl+Shift+Enter: first-frame WebP without caching — `ui/app.py`, `cache.py`
- [ ] Already-cached GIF/WebP copies instantly without a network request, and bumps it to the front of the cache — `ui/app.py`
- [ ] Copy-once on an already-cached item behaves like a normal copy (nothing left to avoid saving) — `ui/app.py`, `ui/grid.py`
- [ ] Clipboard transfer is a file URI (`text/uri-list`) so apps paste the animated file rather than a still — `clipboard.py`
- [ ] Window closes ~150 ms after a successful copy — `ui/app.py`
- [ ] Status messages: `Copying GIF…`, `GIF copied`, `GIF copied · not saved`, `Creating image…`, `Image copied`, `Image copied · not saved` — `ui/app.py`
- [ ] Copy/download/conversion failures surface a readable status instead of crashing — `ui/app.py`
- [ ] Missing `wl-copy` warns `install wl-clipboard` — `clipboard.py`, `ui/app.py`

### Cache

- [ ] Cache directory `~/.cache/gif-search`, manifest at `manifest.json` — `cache.py`
- [ ] Manifest records recency order plus id, description, thumb size, and media type — `cache.py`
- [ ] Atomic manifest writes so a crash cannot wipe it — `cache.py`
- [ ] GIF and WebP variants of the same id are separate, independent cache entries — `cache.py`
- [ ] Cache filenames sanitised so remote ids cannot escape the cache directory; imported basenames (spaces, punctuation) preserved — `cache.py`
- [ ] Large GIFs (>500 KiB) re-encoded via ImageMagick: 380 px max width, 128 colours, no dither, 5% fuzz, optimise layers; first copy only — `cache.py`
- [ ] Compression is skipped/failed gracefully when `magick` is absent, errors, times out, or makes the file bigger — `cache.py`
- [ ] Cached items load as local `file://` URLs, most recent first — `cache.py`
- [ ] `is_cached` / `delete` per media variant; delete also removes the manifest entry — `cache.py`
- [ ] Copy-once files go to a temp dir (`/tmp/gif-search`), never into the cache, because pasted URIs outlive the app — `cache.py`

### Import (Ctrl+I)

- [ ] Opens `kitty -d <cache-dir> yazi <cache-dir>`, one import window at a time — `ui/app.py`
- [ ] On window close, scan the cache directory for new files — `ui/app.py`, `cache.py`
- [ ] New GIFs are registered (and compressed if large); new WebPs registered as-is — `cache.py`
- [ ] Other pictures are converted to first-frame WebP at native size, original deleted — `cache.py`
- [ ] Unreadable/undecodable files are left untouched and not registered — `cache.py`
- [ ] Progress status `Processing imported gifs… n/m` while scanning — `ui/app.py`
- [ ] Missing kitty shows `Could not launch kitty. Is it installed?` — `ui/app.py`
- [ ] Imported items are sorted by file mtime, newest first, ahead of existing entries — `cache.py`

### Delete (Ctrl+D)

- [ ] First Ctrl+D arms delete for 2 s: red border + `Ctrl+D again to delete · any other key cancels` — `ui/grid.py`, `ui/app.py`
- [ ] Second Ctrl+D deletes the cached item and refreshes the cache screen at the same index — `ui/grid.py`, `ui/app.py`
- [ ] Any other key (or the timeout) cancels the pending delete — `ui/grid.py`
- [ ] Delete on a search result is refused with `Can only delete cached items` for 1.5 s — `ui/grid.py`, `ui/app.py`

### Other interaction

- [ ] `/` focuses the search box and selects its text — `ui/grid.py`, `ui/app.py`
- [ ] Escape quits the app — `ui/app.py`
- [ ] After deleting, the cached screen stays up rather than returning to the last search — `ui/app.py`

### Packaging and dev tooling

- [ ] `just setup` / `install` / `update` / `dev` / `uninstall` tasks — `justfile`
- [ ] Install as a global command, plus a `~/.local/share/applications/gif.desktop` entry — `justfile`

### Tests

- [ ] First-frame WebP encoding succeeds; invalid input raises — `tests/test_cache.py`
- [ ] Imported picture becomes WebP at native size — `tests/test_cache.py`
- [ ] Undecodable import is left untouched and unregistered — `tests/test_cache.py`
- [ ] Existing imported WebP is kept byte-identical — `tests/test_cache.py`
- [ ] GIF and WebP cache entries are independent; deleting one keeps the other — `tests/test_cache.py`
- [ ] Copy-once WebP stays outside the cache and is not compressed — `tests/test_cache.py`
- [ ] Imported filenames with spaces remain loadable — `tests/test_cache.py`

## Decisions needed

- **Clipboard:** the current design is Wayland-only (`wl-copy`, `text/uri-list`). Decide whether the rewrite stays Wayland-only or adds X11/macOS/Windows support.
- **External tools:** ImageMagick (GIF compression) and kitty+yazi (import) are hard dependencies. Decide whether to keep them, replace them (e.g. native re-encode, native file picker), or make them optional.
- **Search provider:** Klipy with a user-supplied API key is assumed. Decide whether to keep Klipy or support alternatives.
- **Cached-item identity:** cache keys are remote ids or imported filenames; decide whether the rewrite needs a stable local id separate from the display name.

## Out of scope

<!-- Explicit non-goals for the rewrite. -->
