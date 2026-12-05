# gif-search — Rust rewrite spec

Source of truth for the Rust rewrite. The original Python/PySide6 app in the main
`gif-search` worktree is the behavioural reference; this file wins when the two disagree.

## Scope

`gif-search` is a keyboard-driven desktop utility:

- open it from the CLI (`gif`, or `gif cats` to search immediately) or the desktop entry;
- browse the local library of saved GIFs on the home screen and filter it by name;
- search Klipy and copy a GIF, or its first frame as a still image, to the clipboard;
- import GIFs and pictures into the library.

Target platforms: Linux (Wayland and X11) and macOS. Windows is a later PR.

Done means every checkbox below is satisfied, `just lint` and `just test` pass, and
`just install` produces a working `gif` command plus a desktop entry on Linux or an app bundle on
macOS.

## Terms

- **Library** — the persistent local media directory and its `manifest.json`. Default
  `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`), overridable with
  `library_path` in the config. Previously called the cache; the code module may still be
  named `library`.
- **Home screen** — the grid of library items, shown at launch.
- **Search mode** — the grid of Klipy results after submitting a query.
- **Copy-once** — a copy that is deliberately not added to the library.

## CLI and startup

- [ ] `gif` starts the app; `gif <words…>` joins the words into a query and searches on launch.
- [ ] `-v` / `--version` prints the version and exits, before any config or requirement checks.
- [ ] Startup order: parse args → load and seed config → check requirements → check API key → home screen (or immediate search when a query was given).
- [ ] With no query, the home screen shows the library instead of an empty grid.
- [ ] With a query, the app skips the home screen and runs that search after startup.

### Missing API key

- [ ] When neither `KLIPY_API_KEY` nor the config file provides a key, show a modal before the home screen.
- [ ] The modal explains that a free Klipy key is needed and links to `https://partner.klipy.com/api-keys`; the link opens the user's browser.
- [ ] It contains a single-line input and an OK button; Enter in the input also submits.
- [ ] Submitting writes `api_key` to the config file and continues startup without a network validation call.
- [ ] The modal cannot be dismissed with Escape; quitting the app is still possible.
- [ ] If a key is already available (env var or config), the modal is skipped.

### Startup requirements

- [ ] ImageMagick (`magick` on `PATH`) is a hard requirement; copy compression and import compression depend on it.
- [ ] A clipboard tool is a hard requirement and is checked at startup, not at first copy:
  - Wayland: `wl-copy`;
  - X11: `xclip` or `xsel`;
  - macOS: the built-in pasteboard (always available).
- [ ] Missing requirements show a blocking modal listing every missing tool with install hints (e.g. `pacman -S imagemagick`, `apt install imagemagick wl-clipboard`); the app cannot continue until they are present.
- [ ] The same modal component handles requirement errors, config errors, and API-key input: title, message, optional input, optional link, primary/secondary buttons, centered, blocks interaction behind it.

## Configuration

- [ ] Config file lives at `~/.config/gif-search/config.toml`.
- [ ] `api_key` setting; the `KLIPY_API_KEY` environment variable takes precedence and is never written back to the file.
- [ ] `per_page` setting, default 24, clamped to 8–50 (Klipy's API minimum and maximum).
- [ ] `library_path` setting (optional): the directory that holds saved media and `manifest.json`. Accepts an absolute path or a leading `~`/`$HOME`; relative paths are rejected.
- [ ] `library_path` is not seeded into the file; when the key is absent the default `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`) is used. This is the only setting exempt from the fill-in-missing-keys rule.
- [ ] A `library_path` that is relative, points at an existing file, cannot be created, or exists but is not writable produces a blocking error modal naming the path; the app does not fall back to the default silently.
- [ ] The file is read once at startup; edits require a restart.
- [ ] A missing file is created with every default section filled in.
- [ ] When the file exists, missing keys are filled with their defaults and written back; existing values, unknown keys, and comments are preserved (use `toml_edit`).
- [ ] Malformed TOML, unreadable files, invalid hex colours, invalid keybindings, duplicate bindings, and an invalid `library_path` produce a blocking error modal naming the file and the problem; the app does not silently fall back.
- [ ] No help text/exit-1 path for a missing key: the modal replaces it.

### Colours

- [ ] Every colour painted by the UI is read from a `[colors]` table. No hard-coded colours in app code.
- [ ] Values are `#rrggbb` strings. Alpha is not supported.
- [ ] When a role is missing from the file, insert its default, persist the file, then use it.
- [ ] Defaults (taken from the old app's `STYLE` and grid styling):

  | Role | Default | Used for |
  | --- | --- | --- |
  | `background` | `#1e1e2e` | window and panel background |
  | `surface` | `#313244` | search box, cells, modal surface |
  | `text` | `#cdd6f4` | primary text |
  | `muted` | `#6c7086` | footer hints, placeholders |
  | `accent` | `#89b4fa` | selected cell border, links |
  | `danger` | `#f38ba8` | pending-delete border, errors |
  | `border` | `#313244` | footer top border, dividers |

- [ ] Views use a colour-role struct; raw colour values never appear in view code.
- [ ] A linter forbids colour literals outside the single palette/defaults module.

### Keybindings

- [ ] All keybindings are configurable in a `[keybinds]` table; a value is a combo string or an array of combo strings.
- [ ] Supported modifiers: `ctrl`, `cmd`, `shift`, `alt`. Key names are lowercase (`enter`, `esc`, `left`, `slash`, single characters).
- [ ] Defaults (old app behaviour, with import on Ctrl+I):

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
  | `import` | `"ctrl+i"` |
  | `focus_search` | `"/"` |
  | `quit` | `"esc"` |

- [ ] Invalid or duplicate bindings are a startup error; they are not silently ignored or reset.
- [ ] The footer and any hint text render the configured bindings, translated to the platform's symbols (e.g. `⌃⇧↵` on macOS, `Ctrl+Shift+Enter` on Linux).
- [ ] The defaults stay `ctrl`-based on every platform.

Example file:

```toml
api_key = "your-key"   # optional; KLIPY_API_KEY wins
per_page = 24
# library_path = "~/Seafile/Pictures/gifs"   # optional; defaults to ~/.local/state/gif-search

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
import = "ctrl+i"
focus_search = "/"
quit = "esc"
```

### Colour linter

- [ ] Implement the check as an integration test (`tests/no_hardcoded_colors.rs`) that walks `src/**/*.rs`.
- [ ] It fails on hex literals (`#rrggbb`, `#rgb`) and colour constructors (`rgb`, `rgba`, `hex`, `hsl`, …) outside the palette/defaults module (`src/theme/palette.rs`, exact path may move but there is exactly one exemption).
- [ ] `just lint` runs `cargo fmt --check`, `cargo clippy`, and this test. No `dylint` and no extra toolchain.

## Klipy API

- [ ] Search request: `GET https://api.klipy.com/api/v1/{api_key}/gifs/search` with `q`, `per_page`, `page`; both API key and query are URL-encoded.
- [ ] Send `gif-search/<version>` as the User-Agent.
- [ ] Parse the nested `data.data` payload; keep only items with `type == "gif"`.
- [ ] Per result: string id, `title` as description, `sm` GIF (URL + width + height) as the animated thumbnail, `md` GIF as the copy target.
- [ ] Copy-target fallback is `md → sm` only (never `hd`); a result is skipped when it has no usable `sm` or `md` GIF.
- [ ] Use the response's `has_next` boolean for pagination; do not infer it from result count.
- [ ] Skip incomplete items instead of failing the whole page.
- [ ] An empty first page shows `No results.`; an empty later page stops pagination and restores the footer hints.
- [ ] The API key never appears in logs or error messages.

## Window, layout, and theme

- [ ] Single window titled `gif-search`, default size 1040×720.
- [ ] Layout: search box on top, results grid in the middle, footer pinned to the bottom.
- [ ] The grid is responsive: a cell is 250×190, 8 px inner padding, 6 px gutters, and the window shows as many complete columns as fit with a 250 px minimum cell width. At 1040 px wide that is 4 columns; widening adds columns, narrowing removes them.
- [ ] Selecting a cell never changes its size; the grid reflows instead.
- [ ] The footer has a 1 px top border using the `border` colour and lists the configured
  keybindings for the current screen, each key in brackets in the `accent` colour followed by its
  description in `muted`, wrapping as needed.
- [ ] The footer doubles as the status line: transient messages replace its content temporarily, then the hints return.
- [ ] All colours come from the config (see Configuration).

## Home screen (library)

- [ ] Launch shows library items, most recently used first.
- [ ] Library media is decoded only for cells in the visible window (plus one row below). Only the selected cell animates; the other visible library cells show a still first frame, scaled to the cell size. Off-screen cells are not decoded and show their title.
- [ ] Still frames are produced from the original file in memory, decoding only the first frame; no thumbnail files are written to the library or elsewhere.
- [ ] A library cell shows the file on disk under its name: a file replaced by a later import under the same name shows its new still, and a missing file is never read.
- [ ] On launch the grid has focus and the search box does not: the first thing the user can do is move the selection with the configured movement bindings. Typing on the grid never enters text.
- [ ] The search box is focused only by the `focus_search` binding (default `/`), which also selects its text. Escape then returns focus to the grid.
- [ ] While the search box is focused, typing filters the library live, case-insensitively, against the item's title/description (imported items use their filename stem).
- [ ] Filtering does not call the API and does not hit the network.
- [ ] Clearing the search box returns to the full library.
- [ ] Pressing Enter in the search box leaves the home screen and starts a Klipy search for the typed text.
- [ ] An empty library shows an empty grid with the grid focused (so Escape still quits and `focus_search` still works) and the footer hints visible.
- [ ] Selection is clamped/reset when the filter changes.
- [ ] When the search box loses focus, the filter it applied stays, and the selection is clamped to the filtered list.

## Search and pagination

- [ ] Enter submits the current query at page 1; a blank query is ignored and stays on the home screen.
- [ ] After page 1 results arrive, focus moves to the grid so the keyboard can navigate results. While loading, the search box keeps focus.
- [ ] If the search fails, focus stays in the search box so the query can be retried.
- [ ] Stale responses from an earlier query are discarded (generation counter).
- [ ] Network/server errors show `Search failed: …` in the footer.
- [ ] Only one page request is in flight at a time.
- [ ] When the bottom row of results becomes visible, the next page loads automatically if `has_next` is true.
- [ ] A new search replaces the grid; later pages append without clearing it.
- [ ] Status shows `Searching “…”…` for page 1 and `Loading more gifs…` afterwards.
- [ ] In search mode, editing the query does not change the grid until Enter is pressed. Emptying the field immediately returns to the home screen.

## Results grid

- [ ] Animated GIF thumbnails, scaled to fit the cell while preserving aspect ratio. (Search results only; library cells follow the rules under Home screen.)
- [ ] Off-screen cells pause their animation; scrolling resumes them.
- [ ] Every animation (these thumbnails, the selected library cell, import previews) is decoded at the size it is drawn, never larger than its source. One that is large when fully decoded is streamed: only a few frames are held in memory and the rest are decoded as it plays, trading a little CPU for memory.
- [ ] The selected cell gets a 2 px `accent` border; a cell pending deletion gets a `danger` border.
- [ ] Movement uses the configured `move_*` bindings (defaults `h`/`j`/`k`/`l` and arrows) and is clamped to the available results.
- [ ] The selected cell is kept scrolled into view.
- [ ] Rebuilding the grid preserves the previous scroll offset where possible.
- [ ] Movement keys never hijack typing while a text field has focus.
- [ ] No hover tooltips; the description is not shown on hover (removed from scope).

## Copy actions

Bindings are configurable; defaults are Enter / Ctrl+Enter / Shift+Enter / Ctrl+Shift+Enter.

- [ ] `copy`: download the `md` GIF, save it to the library, and copy it as a file reference.
- [ ] `copy_once`: same GIF pipeline but write to the copy-once directory, never the library.
- [ ] `copy_image`: decode the first frame, encode lossy WebP with quality 82, save it to the library, and copy it.
- [ ] `copy_image_once`: same first-frame WebP pipeline, copy-once only.
- [ ] An already-cached variant copies instantly without a network request and moves to the front of the library's recency order.
- [ ] Copy-once on an already-cached item behaves like a normal copy (there is nothing left to avoid saving).
- [ ] On Linux the clipboard receives a `text/uri-list` file reference; on macOS it receives a native file-URL pasteboard entry. Apps paste the animated file, not a still frame.
- [ ] The window closes after a successful copy.
- [ ] Status messages: `Copying GIF…`, `GIF copied`, `GIF copied · not saved`, `Creating image…`, `Image copied`, `Image copied · not saved`.
- [ ] Download, decode, encode, and clipboard failures surface a readable footer message and never crash the app.
- [ ] A missing clipboard tool at copy time reports `install wl-clipboard` (or the platform equivalent); startup normally prevents this.
- [ ] Copy-once files live in the system temporary directory (`<tmp>/gif-search`), because pasted URIs must survive the app.

## Library and compression

- [ ] Library path resolution: `library_path` from the config when set, otherwise `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`).
- [ ] The library directory is created recursively on first use, along with `manifest.json`.
- [ ] Manifest lives at `manifest.json` inside the library directory, whichever path is configured; nothing is written outside that directory except copy-once temp files.
- [ ] Changing `library_path` never moves, copies, or deletes existing media; the new directory starts empty and the old directory is left untouched (it can be pointed at again later).
- [ ] Two configured libraries are never merged; the manifest is per directory.
- [ ] A synced folder (e.g. `~/Seafile/Pictures/gifs`) works as a library path: only relative reads/writes inside that directory are used, nothing assumes the default location.
- [ ] No migration from the old `~/.cache/gif-search`; the new app starts with an empty library.
- [ ] Manifest records recency order plus id, description, thumbnail dimensions, and media type.
- [ ] Manifest writes are atomic so a crash cannot truncate it.
- [ ] GIF and WebP variants of the same id are independent entries.
- [ ] Filenames are sanitised so remote ids cannot escape the library directory; imported basenames (spaces, punctuation) are preserved.
- [ ] GIFs over 500 KiB are re-encoded with ImageMagick to 380 px max width, 128 colours, no dither, 5% fuzz, optimised layers. Compression runs on first save only.
- [ ] Compression falls back to the original bytes when `magick` errors, times out, or produces a larger/empty file.
- [ ] Library items load as local `file://` URLs, most recent first.
- [ ] `is_cached` and `delete` operate per media variant; deleting removes the manifest entry too.
- [ ] On startup the library directory is scanned for media files that are not in the manifest and they are registered (self-healing for files copied in manually); undecodable files are ignored.

## Import

- [ ] `import` (default Ctrl+I) replaces the grid with an import screen; it does not launch an external terminal file manager.
- [ ] The screen has a drop zone for files dragged from a file manager; it accepts GIF, WebP,
  PNG, and JPEG. Import is drag-and-drop only.
- [ ] Selected files show previews before importing.
- [ ] A "Compress" checkbox is checked by default and applies to GIFs; files at or under 500 KiB are not re-compressed.
- [ ] An "Import" button starts the import and a progress bar next to it shows per-file progress; without compression it completes almost instantly.
- [ ] Files are copied into the library; the originals are left untouched.
- [ ] GIFs stay GIFs (compressed when requested); static images are converted to first-frame WebP at native size.
- [ ] Name collisions get a `-1`, `-2`, … suffix; nothing is overwritten.
- [ ] Undecodable or unsupported files are skipped and counted; the screen reports how many were skipped.
- [ ] Cancel/Escape returns to the previous view without importing.
- [ ] When the import finishes, the app returns to the home screen with the new items first.

## Delete

- [ ] `delete` (default Ctrl+D) on a library item arms deletion for 2 seconds: `danger` border plus `Ctrl+D again to delete · any other key cancels`.
- [ ] A second press deletes the item and refreshes the home screen at the same index.
- [ ] Any other key, or the timeout, cancels the pending delete.
- [ ] On a search result, deletion is refused with `Can only delete cached items` for 1.5 seconds.
- [ ] Deleting affects only the selected media variant, not the other GIF/WebP entry.

## Other interaction

- [ ] `focus_search` (default `/`) focuses the search box and selects its text.
- [ ] Escape with the search box focused moves focus to the grid and keeps the typed text;
  Escape with the grid focused returns from Klipy results to the home library with the full list
  (query cleared); Escape on the home grid quits the app.
- [ ] After deleting, the home screen stays up rather than returning to the last search.
- [ ] All user-visible key hints come from the configured bindings. The footer shows the
  bindings for the current screen, each key bracketed in the accent colour.

## Packaging and dev tooling

- [ ] Create the `justfile`. Bare `just` is a hidden default recipe that runs `just --list`, so entering `just` lists every command without listing the default itself.
- [ ] Recipes: `just run` (development build/run), `just install` (release build + global command + desktop entry), `just uninstall`, `just setup`, `just lint`, `just test`.
- [ ] `just setup` installs the git hooks and any other one-time local setup.
- [ ] Git hooks are plain scripts in `.githooks/`, enabled by setting `core.hooksPath` in `just setup`. No Husky, npm, or Node dependency anywhere in the project.
- [ ] `.githooks/pre-commit` runs `just lint` and blocks the commit on failure. It calls the same recipe used locally; no `--no-verify`, `|| true`, or auto-fix.
- [ ] `just lint` runs `cargo fmt --check`, `cargo clippy`, and the colour linter. Non-interactive, no auto-fix, non-zero exit on failure.
- [ ] `just test` runs `cargo test`.
- [ ] `just install` writes `~/.local/share/applications/gif.desktop` pointing at the installed `gif` binary.
- [ ] README documents Klipy as the only provider, the API-key flow, ImageMagick and clipboard requirements, and the just commands.
- [ ] No CI pipeline for now; the pre-commit hook is the gate.

## Testing

- [ ] Test-driven development is mandatory: write a failing test first, then the implementation.
- [ ] Unit tests cover config parsing/seeding, colour validation, keybinding parsing, per_page clamping, and manifest behaviour.
- [ ] Klipy parsing is tested against JSON fixtures, including the `md → sm` fallback and skipped incomplete entries. Tests never hit the network.
- [ ] UI behaviour is tested headlessly through Rune's `Runtime` (modal, filter, focus handoff, selection, footer), not by eye alone.
- [ ] Cache/library tests are written alongside the library feature: first-frame WebP encoding, invalid input, independent GIF/WebP entries, copy-once isolation, imported filenames with spaces, undecodable imports.
- [ ] `cargo test` passes without a display server.

## Resolved decisions

- **Clipboard:** Wayland and X11 on Linux, plus macOS; Windows comes later.
- **External tools:** kitty/yazi import is removed; ImageMagick is required and checked at startup.
- **Provider:** Klipy only; no alternatives.
- **Library:** `library_path` in the config, defaulting to `$XDG_STATE_HOME/gif-search`; changing it never moves existing media.
- **Identity:** keep remote ids / imported filenames as cache keys; imports resolve collisions with a numeric suffix.
- **UI framework:** Rune, pinned to a `dev` revision with the patch block documented in the `rune` skill.

## Out of scope

- Windows support.
- CI pipeline, Husky, npm, or any Node tooling.
- Importing through kitty/yazi.
- Alternative GIF providers.
- Migrating the old `~/.cache/gif-search` library.
- Hover tooltips on grid cells.
