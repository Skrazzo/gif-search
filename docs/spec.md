# gif-search — Rust rewrite spec

Source of truth for the Rust rewrite. The original Python/PySide6 app in the main
`gif-search` worktree is the behavioural reference; this file wins when the two disagree.

## Scope

`gif-search` is a keyboard-driven desktop utility:

- open it from the CLI (`gif`, or `gif cats` to search immediately) or the desktop entry;
- browse the local library of saved GIFs on the home screen and filter it by name;
- search Klipy and copy a GIF, or its first frame as a still image, to the clipboard;
- import GIFs and pictures into the library.

Target platforms are Windows, macOS and Linux (Wayland and X11).

Done means every checkbox below is satisfied, `just lint` and `just test` pass, and
`just install` produces a working `gif` command on each target platform (on Windows it
installs `gif.exe` under `%LOCALAPPDATA%\Programs\gif-search`; add that directory to your
user `PATH` to run it from any terminal), a desktop entry on
Linux and an app bundle on macOS.

## Terms

- **Library** — the persistent local media directory and its `manifest.json`. Default
  `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`) on Linux and macOS,
  and `%LOCALAPPDATA%\gif-search\library` on Windows (falling back to
  `%USERPROFILE%\AppData\Local\gif-search\library` when `%LOCALAPPDATA%` is empty or
  unset; when both are missing, `XDG_STATE_HOME` then a Windows-absolute `HOME`
  applies, otherwise startup reports no home directory), overridable with
  `library_path` in the config. Previously called the cache; the code module may still be
  named `library`.
- **Home screen** — the grid of library items, shown at launch.
- **Search mode** — the grid of Klipy results after submitting a query.
- **Copy-once** — a copy that is deliberately not added to the library.

## CLI and startup

- [x] `gif` starts the app; `gif <words…>` joins the words into a query and searches on launch.
- [x] `-v` / `--version` prints the version and exits, before any config or requirement checks.
- [x] Startup order: parse args → load and seed config → check requirements → check API key → home screen (or immediate search when a query was given).
- [x] With no query, the home screen shows the library instead of an empty grid.
- [x] With a query, the app skips the home screen and runs that search after startup.

### Missing API key

- [x] When neither `KLIPY_API_KEY` nor the config file provides a key, show a modal before the home screen. An empty `KLIPY_API_KEY` or a blank `api_key` (empty or only spaces) counts as no key.
- [x] The modal explains that a free Klipy key is needed and links to `https://partner.klipy.com/api-keys`; the link opens the user's browser.
- [x] It contains a single-line input and a Save button; Enter in the input also submits.
- [x] Submitting writes `api_key` to the config file and continues startup without a network validation call. The library is already open and the real Klipy source is installed, so a pending query searches immediately and a first-run copy uses the library.
- [x] The modal cannot be dismissed with Escape; quitting the app is still possible.
- [x] If a key is already available (env var or config), the modal is skipped.

### Startup requirements

- [x] ImageMagick is a hard requirement; copy compression and import compression depend on it. The app finds `magick` on `PATH` (on Windows `magick` resolves to `magick.exe`), and on macOS also in `/opt/homebrew/bin`, `/usr/local/bin` and `/opt/local/bin`, because a Finder-launched bundle does not inherit the shell's `PATH`. A tool path containing `/` (or `\` on Windows) is checked directly instead of searching `PATH`. The same lookup is used when spawning `magick`, so detection and execution cannot disagree.
- [x] A clipboard tool is a hard requirement and is checked at startup, not at first copy:
  - Wayland: `wl-copy`;
  - X11: `xclip` or `xsel`;
  - macOS and Windows: the built-in clipboard.
- [x] Missing requirements show a blocking modal listing every missing tool with install hints (e.g. `pacman -S imagemagick`, `apt install imagemagick wl-clipboard`); the app cannot continue until they are present.
- [x] The same modal component handles requirement errors, config errors, and API-key input: title, message, optional input, optional link, a primary button, optionally dismissable with Escape or an outside click, centered, blocks interaction behind it.

## Configuration

- [x] Config file lives at `~/.config/gif-search/config.toml` on Linux and macOS and at `%APPDATA%\gif-search\config.toml` on Windows. An empty or unset `%APPDATA%` falls back to a Windows-absolute `HOME`, then a Windows-absolute `%USERPROFILE%` (a MSYS-style `/c/...` `HOME` is ignored in favour of `%USERPROFILE%`).
- [x] `api_key` setting; the `KLIPY_API_KEY` environment variable takes precedence and is never written back to the file.
- [x] `per_page` setting, default 24, clamped to 8–50 (Klipy's API minimum and maximum).
- [x] `grid_min_side` sets the minimum thumbnail cell side in logical pixels for all grids and accepts a positive integer. When absent, startup seeds 250 logical pixels at a primary display height of 1440 logical pixels, scaled proportionally and rounded to the nearest positive integer. Display height is physical height divided by display scale. If there is no primary designation, use the first display. If no usable display height is reported, seed 198. Saved values are preserved across display changes. An older `grid_columns` setting migrates to the matching thumbnail size at the default window width.
- [x] `library_path` setting (optional): the directory that holds saved media and `manifest.json`. Accepts an absolute path or a leading `~`/`$HOME`; relative paths are rejected. On Windows `\` works as a separator after the prefix — in hand-edited TOML use a single-quoted literal string (`'~\Pictures\Gifs'`) or forward slashes, since `"\P"` is not a valid basic-string escape. A missing, empty, or non-Windows-absolute `HOME` (e.g. a MSYS `/c/...` value) falls back to `%USERPROFILE%`.
- [x] `library_path` is not seeded into the file; when the key is absent the platform default described under [Terms](#terms) is used. This is the only setting exempt from the fill-in-missing-keys rule.
- [x] A `library_path` that is relative, points at an existing file, cannot be created, or exists but is not writable produces a blocking error modal naming the path; the app does not fall back to the default silently.
- [x] `focus_search_on_startup` setting (default `false`), seeded into the file. When `true`, launch focuses the search box instead of the grid.
- [x] `debounce_ms` setting (default `1000`), seeded into the file: how long typing must pause before a Klipy search fires. A missing key is seeded; a non-integer or non-positive value is a startup error modal like any other invalid key.
- [x] Manual config edits take effect on the next launch.
- [x] Ctrl+, opens Settings over the active grid or search field, and the footer lists the shortcut. Edit the minimum thumbnail size, library folder, search debounce (`debounce_ms`) and startup focus (`focus_search_on_startup`, a checkbox) there, browse for a folder, or clear the folder field to use the default. Save writes all values to the config. Thumbnail size applies immediately, debounce and startup focus apply to the behaviour from then on, and the folder applies after restart. An invalid value keeps the form open with an error. Cancel and Escape discard the draft.
- [x] The Settings button `Open config folder` opens the directory containing `config.toml` in the system file manager and leaves the draft open.
- [x] A missing file is created with every default section filled in.
- [x] When the file exists, missing keys are filled with their defaults and written back; existing values, unknown top-level keys, and comments are preserved (use `toml_edit`). An unknown action name in `[keybinds]` is an invalid binding.
- [x] Malformed TOML, unreadable files, invalid hex colours, invalid keybindings, duplicate bindings, and an invalid `library_path` produce a blocking error modal naming the file and the problem; the app does not silently fall back.
- [x] No help text/exit-1 path for a missing key: the modal replaces it.

### Colours

- [x] Every colour painted by the UI is read from a `[colors]` table. No hard-coded colours in app code.
- [x] Values are `#rrggbb` strings. Alpha is not supported.
- [x] When a role is missing from the file, insert its default, persist the file, then use it.
- [x] Defaults (taken from the old app's `STYLE` and grid styling):

  | Role | Default | Used for |
  | --- | --- | --- |
  | `background` | `#1e1e2e` | window and panel background |
  | `surface` | `#313244` | search box, cells, modal surface |
  | `text` | `#cdd6f4` | primary text |
  | `muted` | `#6c7086` | footer hints, placeholders |
  | `accent` | `#89b4fa` | selected cell border, links |
  | `danger` | `#f38ba8` | pending-delete border, errors |
  | `border` | `#313244` | footer top border, dividers |

- [x] Views use a colour-role struct; raw colour values never appear in view code.
- [x] A linter forbids colour literals outside the single palette/defaults module.

### Keybindings

- [x] All keybindings are configurable in a `[keybinds]` table; a value is a combo string or an array of combo strings.
- [x] Supported modifiers: `ctrl`, `cmd`, `shift`, `alt`. Key names are lowercase (`enter`, `esc`, `left`, single characters such as `/`). A combo fires only with exactly its modifiers; `cmd` combos fire only on macOS. The macOS glyphs of named keys (`↵ ⎋ ← → ↑ ↓`) are refused as single-character keys, so no two bindings render the same hint.
- [x] Defaults (old app behaviour, with import on Ctrl+I):

  | Action | Default |
  | --- | --- |
  | `move_left` | `["h", "left"]` |
  | `move_right` | `["l", "right"]` |
  | `move_up` | `["k", "up"]` |
  | `move_down` | `["j", "down"]` |
  | `copy` | `"enter"` |
  | `copy_once` | `"ctrl+enter"` |
  | `copy_image` | `"shift+enter"` |
  | `copy_image_once` | `"ctrl+shift+enter"` |
  | `delete` | `"ctrl+d"` |
  | `rename` | `"ctrl+r"` |
  | `import` | `"ctrl+i"` |
  | `focus_search` | `"/"` |
  | `quit` | `"esc"` |

- [x] Invalid or duplicate bindings are a startup error; they are not silently ignored or reset.
- [x] The footer and any hint text render the configured bindings, translated to the platform's symbols (e.g. `⌃⇧↵` on macOS, `Ctrl+Shift+Enter` on Linux).
- [x] The defaults stay `ctrl`-based on every platform.

Example file:

```toml
api_key = "your-key"   # optional; KLIPY_API_KEY wins
per_page = 24
focus_search_on_startup = false
debounce_ms = 1000
# grid_min_side = 220    # optional override, see display-based default above
# library_path = "~/Seafile/Pictures/gifs"   # optional override

[colors]
background = "#1e1e2e"
surface = "#313244"
text = "#cdd6f4"
muted = "#6c7086"
accent = "#89b4fa"
danger = "#f38ba8"
border = "#313244"

[keybinds]
move_left = ["h", "left"]
move_right = ["l", "right"]
move_up = ["k", "up"]
move_down = ["j", "down"]
copy = "enter"
copy_once = "ctrl+enter"
copy_image = "shift+enter"
copy_image_once = "ctrl+shift+enter"
delete = "ctrl+d"
rename = "ctrl+r"
import = "ctrl+i"
focus_search = "/"
quit = "esc"
```

### Colour linter

- [x] Implement the check as an integration test (`tests/no_hardcoded_colors.rs`) that walks `src/**/*.rs`.
- [x] It fails on hex literals (`#rrggbb`, `#rgb`) and colour constructors (`rgb`, `rgba`, `hex`, `hsl`, …) outside the palette/defaults module (`src/theme/palette.rs`, exact path may move but there is exactly one exemption).
- [x] `just lint` runs `cargo fmt --check`, `cargo clippy`, and this test. No `dylint` and no extra toolchain.

## Klipy API

- [x] Search request: `GET https://api.klipy.com/api/v1/{api_key}/gifs/search` with `q`, `per_page`, `page`; both API key and query are URL-encoded.
- [x] Send `gif-search/<version>` as the User-Agent.
- [x] Parse the nested `data.data` payload; keep only items with `type == "gif"`.
- [x] Per result: string id, `title` as description, `sm` GIF (URL + width + height) as the animated thumbnail, `md` GIF as the copy target.
- [x] The copy target's file size is kept when the response carries one (`size`, bytes); a result without it is still valid.
- [x] Copy-target fallback is `md → sm` only (never `hd`); a result is skipped when it has no usable `sm` GIF (its thumbnail).
- [x] Use the response's `has_next` boolean for pagination; do not infer it from result count.
- [x] Skip incomplete items, and items with a wrongly typed field, instead of failing the whole page.
- [x] An empty first page shows `No results.`; an empty later page stops pagination and restores the footer hints.
- [x] Search and thumbnail requests time out after 15 seconds: a stalled server reports `Klipy timed out` and the request slot drains like any other error, instead of blocking later searches forever.
- [x] The API key never appears in logs or error messages.

## Window, layout, and theme

- [x] Single window titled `gif-search`, default size 1056×720. On macOS and Windows the caption controls are hidden and the header acts as the drag handle. On Windows the window opens centered in the work area of the monitor under the pointer.
- [x] Layout: header on top, results grid in the middle, footer pinned to the bottom.
- [x] The header is one row: the search box, with a back button to its left in search mode and on the import screen (which shows the title `Import files` in place of the search box). The search box has no fill and no border; a 1 px divider in the `border` colour spans the window under the header.
- [x] The back arrow sits on the same text line as the search text or title beside it (shared baseline).
- [x] The back button does what the `quit` binding does on that screen's grid: it returns to the home screen. It is not shown on the home screen.
- [x] The grid starts 8 px below the divider, and its left and right edges line up with the search box text inset (16 px from the window edge).
- [x] The grid uses square cells with 8 px gutters. It fits as many columns as the minimum thumbnail size allows and stretches the cells equally to fill the row. The grid keeps at least one column.
- [x] A cell is a `surface` box with 4 px inner padding holding the media (4 px clear on every side, including when selected: the selection ring is drawn just outside the box), and a caption line under the box, outside it: the name on the left, truncated, and the file size on the right in `muted`, or in `accent` for a library entry with `compression_failed` (see Library and compression), as a sign the GIF could not be compressed.
- [x] File size reads `412 KB` below 1 MB and `1.2 MB` from there up (1024-based). Library and import cells read it from the file; a search result shows the size Klipy reported and no size when it reported none.
- [x] A visible cell whose media is still on its way shows the text `Loading...` in `muted` in place of the media.
- [x] Every corner radius is 8 px: grid cells, buttons, inputs, the modal and the drop zone. The checkbox (3 px on a small box) and the progress bar (a pill) keep their own.
- [x] Every grid in the app (home, search, import) uses this same cell and the same movement bindings.
- [x] Selecting a cell never changes its size or moves its neighbours; resizing the window or changing the minimum thumbnail size reflows the grid.
- [x] The footer has a full-width 1 px top border using the `border` colour. Its contents use the same horizontal inset as the search box and grid. It shows the first binding for movement, copy, search and quit or back where they apply, plus remove on the import screen and Settings. Keys appear in brackets in the `accent` colour, with descriptions in `muted`. The hints wrap as needed.
- [x] The footer doubles as the status line: transient messages replace its content temporarily, then the hints return.
- [x] All colours come from the config (see Configuration).
- [x] The divider under a dialog title uses the configured `border` colour.

## Home screen (library)

- [x] Launch shows library items, most recently used first.
- [x] Library media is decoded only for cells in the visible window (plus one row below). Only the selected cell animates; the other visible library cells show a still first frame, scaled to the cell size. Off-screen cells are not decoded. Rows further than one window from the viewport are not built at all (except the selected cell's row), so a keypress costs the same in a library of 200 or 8,000 items.
- [x] Still frames are produced from the original file in memory, decoding only the first frame; no thumbnail files are written to the library or elsewhere.
- [x] A library cell shows the file on disk under its name: a file replaced by a later import under the same name shows its new still, and a missing file is never read.
- [x] On launch the grid has focus and the search box does not: the first thing the user can do is move the selection with the configured movement bindings. Typing on the grid never enters text.
- [x] When `focus_search_on_startup` is `true`, launch focuses the search box instead of the grid.
- [x] The search box is focused only by the `focus_search` binding (default `/`), which also selects its text. Escape then returns focus to the grid.
- [x] While the search box is focused, typing filters the library live, case-insensitively, against the item's title/description (imported items use their filename stem).
- [x] While the search box is focused, `delete`, `rename` and `import` do nothing: they act on the grid only.
- [x] Filtering does not call the API and does not hit the network.
- [x] Clearing the search box returns to the full library.
- [x] Typing pauses `debounce_ms` fire a Klipy search automatically: the grid then shows the filtered library hits first (most-recent-first) with the Klipy results appended after them. Editing restarts the wait; emptying the box cancels it and returns to the full library.
- [x] Pressing Enter in the search box never starts a search: it moves focus to the grid. A pending debounce still fires on its timer. Pressing Enter with an empty query moves focus to the grid without searching.
- [x] An empty library shows an empty grid with the grid focused (so `quit` still quits and `focus_search` still works) and the footer hints visible.
- [x] Selection is clamped/reset when the filter changes.
- [x] When the search box loses focus, the filter it applied stays, and the selection is clamped to the filtered list.

## Search and pagination

- [x] Typing pauses `debounce_ms` fire the page 1 request; a blank query is ignored and stays on the home screen. No status change happens during the wait; `Searching` shows once the request fires.
- [x] After page 1 results arrive, focus moves to the grid so the keyboard can navigate results. While loading, the search box keeps focus.
- [x] If the search fails, focus still moves to the grid; the footer shows `Search failed: …` while the query stays in the box for editing and the grid keeps the library hits.
- [x] Stale responses from an earlier query are discarded (generation counter).
- [x] Network/server errors show `Search failed: …` in the footer.
- [x] Only one page request is in flight at a time. Page requests and thumbnail downloads run off the UI thread, so the window can process input while waiting for Klipy.
- [x] When the bottom row of results becomes visible, the next page loads automatically if `has_next` is true.
- [x] A new search shows the filtered library hits first and replaces the remote results; later pages append remote results without clearing the list. A result whose id is already shown is skipped, and a later page holding only such repeats ends pagination.
- [x] Status shows `Searching “…”…` for page 1 and `Loading more gifs…` afterwards.
- [x] In search mode, editing the query restarts the debounce wait instead of changing the grid. Emptying the field immediately returns to the home screen and cancels a pending search.

## Results grid

- [x] Animated GIF thumbnails, scaled to fit the cell while preserving aspect ratio. (Search results only; library cells follow the rules under Home screen.)
- [x] Off-screen cells pause their animation; scrolling resumes them.
- [x] Every animation (these thumbnails, the selected library cell, import previews) is decoded at the size it is drawn, never larger than its source. One that is large when fully decoded is streamed: only a few frames are held in memory and the rest are decoded as it plays, trading a little CPU for memory.
- [x] The selected cell's box gets a 2 px `accent` border; a cell pending deletion gets a `danger` border. The caption is outside the border.
- [x] Movement uses the configured `move_*` bindings (defaults `h`/`j`/`k`/`l` and arrows) and is clamped to the available results.
- [x] A cell for a Klipy result renders its whole cell (media and caption) at 0.85 opacity; library cells render fully opaque, so the two sources are told apart.
- [x] The selected cell is kept scrolled into view.
- [x] Rebuilding the grid preserves the previous scroll offset where possible.
- [x] Movement keys never hijack typing while a text field has focus.
- [x] No hover tooltips; the description is not shown on hover (removed from scope).

## Copy actions

Bindings are configurable; defaults are Enter / Ctrl+Enter / Shift+Enter / Ctrl+Shift+Enter.

- [x] `copy`: download the `md` GIF, save it to the library, and copy it as a file reference.
- [x] `copy_once`: same GIF pipeline but write to the copy-once directory, never the library.
- [x] `copy_image`: decode the first frame, encode lossy WebP with quality 82, save it to the library, and copy it.
- [x] `copy_image_once`: same first-frame WebP pipeline, copy-once only.
- [x] An already-cached variant copies instantly without a network request and moves to the front of the library's recency order.
- [x] Copy-once on an already-cached item behaves like a normal copy (there is nothing left to avoid saving).
- [ ] On Linux the clipboard receives a `text/uri-list` file reference; on macOS it receives a native file-URL pasteboard entry, and on Windows it receives a native file drop (`CF_HDROP`). Apps paste the animated file, not a still frame.
- [x] The window closes after a successful copy.
- [x] Status messages: `Copying GIF…`, `GIF copied`, `GIF copied · not saved`, `Creating image…`, `Image copied`, `Image copied · not saved`.
- [x] Download, decode, encode, and clipboard failures surface a readable footer message and never crash the app.
- [x] A missing clipboard tool at copy time reports `install wl-clipboard` (or the platform equivalent); startup normally prevents this.
- [x] Copy-once files live in the system temporary directory (`<tmp>/gif-search`), because pasted URIs must survive the app.

## Library and compression

- [x] Library path resolution: `library_path` from the config when set, otherwise the platform default described under [Terms](#terms).
- [x] The library directory is created recursively on first use, along with `manifest.json`.
- [x] Manifest lives at `manifest.json` inside the library directory, whichever path is configured; nothing is written outside that directory except copy-once temp files.
- [x] Changing `library_path` never moves, copies, or deletes existing media; the new directory starts empty and the old directory is left untouched (it can be pointed at again later).
- [x] Two configured libraries are never merged; the manifest is per directory.
- [x] A synced folder (e.g. `~/Seafile/Pictures/gifs`) works as a library path: only relative reads/writes inside that directory are used, nothing assumes the default location.
- [x] No migration from the old `~/.cache/gif-search`; the new app starts with an empty library.
- [x] Manifest records recency order plus id, title, thumbnail dimensions (0 for imported files), media type, and `compression_failed` (true when compression ran but the original was kept; false or absent otherwise, so older manifests still load).
- [x] Manifest writes are atomic so a crash cannot truncate it.
- [x] GIF and WebP variants of the same id are independent entries.
- [x] Filenames are sanitised so remote ids cannot escape the library directory; imported basenames (spaces, punctuation) are preserved. Leading dots are dropped, so no name (an import, a rename) becomes a hidden file the scan would ignore. On Windows, trailing spaces and dots are trimmed, `< > : " / \ | ? *` and control characters become `_`, and reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, case-insensitive, before any extension) gain a leading `_`.
- [x] GIFs over 500 KiB are re-encoded with ImageMagick to 380 px max width, 128 colours, no dither, 5% fuzz, optimised layers. When the best result so far is still over 1.5 MiB (including when the first pass errored, timed out, or was empty or not smaller, so the best so far is the original), a second pass re-encodes the original (not the first result) to 280 px, 64 colours, 10% fuzz, with the same other settings and its own timeout. Compression runs on first save only.
- [x] A pass result counts only when it is non-empty and smaller than the original; the smallest one is kept. When no pass beats the original (`magick` errors, times out, or produces a larger/empty file), the original bytes are kept and the entry gets `compression_failed`, so it is not retried. GIFs at or under 500 KiB, imports with "Compress GIFs" unchecked, and non-GIF media never get it.
- [x] Library items load as local `file://` URLs, most recent first.
- [x] Lookup and delete operate per media variant; deleting removes the manifest entry too.
- [x] On startup the library directory is scanned for media files that are not in the manifest (self-healing for files copied in manually). Entries whose file is gone are dropped, and temp files an earlier run left behind (it quit mid-write) are removed; the running app's own temp files and other dot files are left alone.
- [x] Each new file goes through the import pipeline with compression on, the same code the import screen runs, not a second implementation: a GIF over 500 KiB is compressed, PNG/JPEG becomes a first-frame WebP, WebP and small GIFs are registered as they are.
- [x] The result replaces the file in the library directory under the same name. A converted PNG/JPEG is replaced by its WebP and then renamed to `<name>.webp` (when that is already taken, `<name>-1.webp`, `<name>-2.webp`, …, so nothing is overwritten). Nothing is duplicated, and a file is only replaced after its new version is fully written.
- [x] A conversion interrupted before its rename leaves a WebP under the `.png`/`.jpg` name; the next startup scan renames it to `<name>.webp` like any other, so a restart never yields a duplicate or loses the picture.
- [x] The scan runs in the background: the home screen shows the existing library immediately, the footer shows `Optimising N new files…` (the same wording for N = 1), and each file appears at the front when it is done.
- [x] New files are taken oldest mtime first (equal mtimes by file name), so they end newest first with the most recently modified at the very front. A file waiting for ImageMagick holds back the newer files behind it; files that need no rewrite are registered at launch when nothing older is waiting.
- [x] Other footer messages (copy, delete, search status) take precedence over the optimising count while they show.
- [ ] An undecodable file is ignored and left untouched. A file not finished when the app closes is picked up by the next startup scan.

## Import

- [x] `import` (default Ctrl+I) replaces the grid with an import screen; it does not launch an external terminal file manager.
- [x] The screen has a drop zone for files dragged from a file manager; it accepts GIF, WebP,
  PNG, and JPEG. Browse opens the native file chooser for the same formats and queues the selected files.
- [x] Dropped files show in the shared grid under the controls, each with its preview, file name and size.
- [x] The grid has focus: the movement bindings move the selection, and `delete` removes the selected file from the pending list with a single press. Nothing on disk is touched.
- [x] Controls sit in one row under the drop zone, in this order: the "Import" button, the "Browse…" button, the "Compress GIFs" checkbox, then the progress bar filling the remaining width.
- [x] The "Import" button is filled with the `accent` colour and starts the import.
- [x] The "Compress GIFs" checkbox is checked by default and shows a check mark inside the box when checked; it applies to GIFs, and files at or under 500 KiB are not re-compressed.
- [x] The progress bar is shown only while files are being imported and shows per-file progress; without compression it completes almost instantly.
- [x] Files are copied into the library; the originals are left untouched.
- [x] GIFs stay GIFs (compressed when requested); static images are converted to first-frame WebP at native size.
- [x] Name collisions get a `-1`, `-2`, … suffix; nothing is overwritten.
- [ ] Undecodable or unsupported files are skipped and counted; the screen reports how many were skipped.
- [x] The back button or the `quit` binding returns to the previous view without importing.
- [x] When the import finishes, the app returns to the home screen with the new items first, clearing any parked search state (query, pending request and generation) so a late search page cannot land on the home grid.

## Delete

- [x] `delete` (default Ctrl+D) on a library item arms deletion for 2 seconds: `danger` border plus `Ctrl+D again to delete · any other key cancels`.
- [x] A second press deletes the item and refreshes the home screen at the same index.
- [x] Any other key, or the timeout, cancels the pending delete.
- [x] On a search result, deletion is refused with `Can only delete cached items` for 1.5 seconds.
- [x] Deleting affects only the selected media variant, not the other GIF/WebP entry.
- [x] If deletion fails, the item, its file, and the manifest are left unchanged. If restoring the manifest after a failed removal itself fails, the bytes stay on disk and the next startup scan re-adopts the file; nothing is silently lost.

## Rename

- [x] `rename` (default Ctrl+R) on a library item opens a modal with a single-line input holding the item's current name, selected, and a "Save" button. It uses the shared modal component.
- [x] Enter or "Save" renames; Escape closes the modal and changes nothing.
- [x] Renaming changes the title and the file on disk (`<name>.<ext>`, sanitised like any other library filename). An imported item's id follows the new name; a Klipy item keeps its id, so it is still recognised as already saved.
- [x] A blank name, or a name another file of the same type already has, keeps the modal open with the reason shown; nothing is overwritten, not even a file that appears on disk during the rename. On Windows a rename that only changes letter case is allowed, and on filesystems without hard links (exFAT/FAT32, most network shares) the move falls back to a direct rename. If the move or manifest save fails, the file is rolled back and everything is left unchanged; if the rollback itself fails, the bytes stay on disk and the next startup scan re-adopts them. An unchanged name just closes the modal.
- [x] After a rename the home grid refreshes with the item in the same position and still selected; the recency order and any active filter are unchanged.
- [x] On a search result, renaming is refused with `Can only rename library items` for 1.5 seconds.
- [x] Renaming affects only the selected media variant, not the other GIF/WebP entry.

## Other interaction

- [x] `focus_search` (default `/`) focuses the search box and selects its text.
- [x] Escape with the search box focused moves focus to the grid and keeps the typed text (always
  the Escape key, whatever `quit` is bound to); the `quit` binding (default Escape) with the grid
  focused returns from Klipy results to the home library with the full list (query cleared), and
  on the home grid quits the app.
- [x] After deleting, the home screen stays up rather than returning to the last search.
- [x] Ctrl+? or the Shortcuts footer hint opens a panel directly above the hint, leaving the footer undimmed. It lists every configured binding, including alternate keys, and the fixed Settings and Shortcuts shortcuts. Escape, Ctrl+?, or clicking outside dismisses it.

## Packaging and dev tooling

- [x] Create the `justfile`. Bare `just` is a hidden default recipe that runs `just --list`, so entering `just` lists every command without listing the default itself.
- [x] The [justfile](../justfile) lists the build, install and development recipes.
- [x] `just setup` installs the git hooks and any other one-time local setup.
- [x] Git hooks are plain scripts in `.githooks/`, enabled by setting `core.hooksPath` in `just setup`. No Husky, npm, or Node dependency anywhere in the project.
- [x] `.githooks/pre-commit` runs `just lint && just test` and blocks the commit on failure. It calls the same recipes used locally; no `--no-verify`, `|| true`, or auto-fix.
- [x] `just lint` runs `cargo fmt --check`, `cargo clippy`, and the colour linter. Non-interactive, no auto-fix, non-zero exit on failure.
- [x] `just test` runs `cargo test`.
- [x] On Linux, `just install` writes `~/.local/share/applications/gif.desktop` pointing at the installed `gif` binary.
- [x] README documents Klipy as the only provider, the API-key flow, ImageMagick and clipboard requirements, and the just commands.
- [x] No CI pipeline for now; the pre-commit hook is the gate.

## Testing

- [x] Test-driven development is mandatory: write a failing test first, then the implementation.
- [x] Unit tests cover config parsing/seeding, colour validation, keybinding parsing, per_page clamping, and manifest behaviour.
- [x] Klipy parsing is tested against JSON fixtures, including the `md → sm` fallback and skipped incomplete entries. Tests never hit the network.
- [x] UI behaviour is tested headlessly through Rune's `Runtime` (modal, filter, focus handoff, selection, footer), not by eye alone.
- [x] Unit tests cover the new config keys (parsing, seeding, invalid values), and headless `Runtime` tests cover debounce ordering (library hits first), Enter/auto defocus, remote-cell opacity and startup focus.
- [x] Cache/library tests are written alongside the library feature: first-frame WebP encoding, invalid input, independent GIF/WebP entries, copy-once isolation, imported filenames with spaces, undecodable imports.
- [x] `cargo test` passes without a display server.

## Resolved decisions

- **Clipboard:** Native file references on Windows and macOS, and URI lists on Wayland and X11.
- **External tools:** kitty/yazi import is removed; ImageMagick is required and checked at startup.
- **Provider:** Klipy only; no alternatives.
- **Library:** `library_path` in the config, with the platform default described under [Terms](#terms); changing it never moves existing media.
- **Identity:** keep remote ids / imported filenames as cache keys; imports resolve collisions with a numeric suffix.
- **UI framework:** Rune, pinned to a `dev` revision with the patch block documented in the `rune` skill.

## Out of scope

- CI pipeline, Husky, npm, or any Node tooling.
- Importing through kitty/yazi.
- Alternative GIF providers.
- Migrating the old `~/.cache/gif-search` library.
- Hover tooltips on grid cells.
