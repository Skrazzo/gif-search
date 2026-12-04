# Phase 2 — work order

Read [`docs/spec.md`](spec.md) first; it is the product truth. This file is the phase-2
execution plan, written to follow the rules in `.opencode/skills/testing/SKILL.md` and
`.opencode/skills/rune/SKILL.md` — read both before the first task. Phase 1 (CLI, config,
colours, keybinds, requirements, modal, Klipy, search/pagination, empty home shell) is
complete and merged.

Phase 2 makes the app useful: **a real library plus the copy pipeline**. Import and delete
are phase 3.

## What phase 1 already gives you

Reuse these instead of reintroducing anything. They are the single source of truth the
tests must derive from.

| Thing | Where |
| --- | --- |
| `WINDOW_SIZE`, `AppState`, `Mode`, `start(StartOptions { .. })`, `view`, `on_key`, `poll`, `apply_page` | `src/app.rs` |
| `DEFAULT_PER_PAGE`, `MIN_PER_PAGE`, `MAX_PER_PAGE`, `Config::load`, `load_with_env`, `set_api_key` | `src/config.rs` |
| `keybinds::DEFAULTS`, `Action::ALL`, `Keybinds::get`, `Combo::render_on` | `src/keybinds.rs` |
| `palette::DEFAULTS`, typed colours on `Config::colors` | `src/theme/` |
| `requirements::Env` (injected `os`, `session`, `path`, `is_executable`) | `src/requirements.rs` |
| `GifSource`, `HttpSource::request_url/user_agent`, `parse_search_response`, `EmptySource` | `src/klipy.rs` |
| `grid::CELL_WIDTH/HEIGHT/GUTTER/PADDING/columns`, `footer::hints/view` | `src/ui/` |
| `Modal`, `ModalAction`, `modal::Handlers` | `src/ui/modal.rs` |
| `tests/no_duplicated_defaults.rs`, `tests/no_hardcoded_colors.rs` | `tests/` |

`main.rs` stays a thin binary over `src/lib.rs`; all logic is in the library so tests import
`gif_search::…`.

## Ground rules

- **TDD.** Write the failing test first, run it, confirm it fails for the right reason,
  implement, then `just lint && just test` must pass before the commit. The pre-commit hook
  runs exactly that gate.
- **Every bug or review comment gets a regression test** named after the user-visible
  outcome, kept forever.
- **Never duplicate production data in a test** (`testing` skill, HARD RULE). Derive from
  `DEFAULT_PER_PAGE`, `MIN_PER_PAGE`, `MAX_PER_PAGE`, `palette::DEFAULTS`, `keybinds::DEFAULTS`,
  `footer::hints(&Keybinds::default())`, `app::WINDOW_SIZE`, `grid::CELL_*`,
  `Manifest`/`Entry` constants, and the status constants you add. A literal like `250.0`,
  `#1e1e2e`, `"Ctrl+Enter"`, `1040.0, 720.0`, or a seeded TOML line will be flagged by
  `tests/no_duplicated_defaults.rs`.
- **Behaviour, not getters.** Assert that the app recognises a binding, reaches the
  clipboard, writes the file, moves the selection, or closes. Delete tests that only restate
  a constant.
- One task per commit: `phase 2: <task name>`.
- Never edit `docs/spec.md`. Ambiguity → stop and ask.
- Git hygiene: read `git status` / `git diff`, stage explicit paths. `git add -A` only when
  every change is yours.
- No dependency outside the list below without asking.
- Nothing from "Not in phase 2", and no dead UI for it.
- **Update the skills.** Anything you had to discover about Rune goes into
  `.opencode/skills/rune/SKILL.md`; anything about test mechanics or the single-source rule
  into `.opencode/skills/testing/SKILL.md`. A task is not done until its notes are written.

## Allowed crates

Existing: `rune`, `serde`, `serde_json`, `toml_edit`, `ureq`, `percent-encoding`, plus
`tempfile` (dev).

**No new crate is needed.** Rune decodes and animates GIF/WebP itself (verified at our pin:
`crates/rune/src/image/animated.rs`), ImageMagick does compression and first-frame WebP,
and clipboard writes shell out to the system tool. Need `image`, `webp`, `arboard`, or an
async runtime → stop and ask.

## Module layout (additions)

```
src/library/mod.rs      resolve dir, load/save, scan, add, delete, recency
src/library/paths.rs    library_path expansion + validation
src/library/manifest.rs Manifest, Entry, atomic read/write
src/clipboard.rs        Clipboard trait, SystemClipboard (wayland/x11/macos), uri-list
src/imaging.rs          magick runner: compress_gif, first_frame_webp
```

New production constants (tests derive from these, never repeat the numbers):
`library::MAX_GIF_BYTES`, `library::COMPRESS_MAX_WIDTH`, `library::COMPRESS_COLORS`,
`library::COMPRESS_FUZZ`, `imaging::WEBP_QUALITY`, `app::STATUS_*`.

---

## Task 1 — library path and directories

**Files:** `src/config.rs`, `src/library/paths.rs`, `tests/library_paths.rs`

- `library_path` optional in config, **not seeded**; absent →
  `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`) from an injected env.
- Expand a leading `~` / `$HOME`, then normalise; create with `create_dir_all`.

**Tests first (behaviour, injected `HOME`/`XDG_STATE_HOME`/`tempdir`):**
- no key → the default location is used and the config file gains no `library_path` line.
- a `~`-prefixed value resolves under the injected home and the directory is created.
- `$HOME`-prefixed value resolves identically.
- a relative value is refused with an error that names the value (no silent fallback).
- a path that exists as a file, or exists unwritable, is refused naming the path.
- calling resolution twice creates nothing twice and is idempotent.
- default falls back to `$HOME/.local/state` when `XDG_STATE_HOME` is unset.

---

## Task 2 — manifest

**Files:** `src/library/manifest.rs`, `src/library/mod.rs`, `tests/manifest.rs`

`Entry { id, title, file, kind: Gif|Webp, width, height, source: Remote|Import, added_at }`,
`Manifest { version, entries }`; vector order **is** recency, newest first.

**Tests first:**
- a directory with no manifest loads as empty and saves into a valid manifest.
- save → load is lossless for every field of every `Entry`.
- save is atomic: temp file in the same directory + rename; an injected write failure leaves
  the previous manifest readable and no temp file behind.
- corrupt JSON is an error naming the manifest path, and the file is neither overwritten nor
  reset.
- `bump(id, kind)` brings exactly that variant to the front and preserves the relative order
  of the rest (two variants of one id are independent).
- `add` sanitises ids that would escape the directory (`../x`, `a/b`, `..`) into flat names,
  and those entries still resolve to a path inside the directory.
- an imported basename with spaces/punctuation keeps them.
- a filename collision gets a numeric suffix and overwrites nothing.
- `delete` removes the entry and its file, and the other variant of the same id survives.

---

## Task 3 — images in the grid

**Files:** `src/ui/grid.rs`, `src/app.rs`, `src/library/mod.rs`, `tests/ui_images.rs`

Phase 1 renders a title in each cell. Phase 2 renders the media, scaled to fit the cell
while preserving aspect ratio, animating GIF/WebP. Rune has this built in: an `ImageCache`
created in `AppSpec::setup` with the waker, `cache.file(path, size_pt, scale)` →
`Image`, painted with `.pixels(image.pixels())`. Verify against the pinned source at
`~/.cargo/git/checkouts/rune-*/f80b698/crates/rune/src/image{,.rs,/animated.rs}` before
writing code; it decodes GIF/WebP/APNG, composites frames on the cache worker and only
advances an animation while it is drawn.

**Tests first:**
- a cell for a library item exposes an image element with the cell's key (or a documented
  sub-key) and a non-zero painted rect.
- the image fits inside the 250×190 cell and keeps the source aspect ratio (portrait, square,
  and wide sources all assert within the same bounds; derive bounds from `grid::CELL_*`).
- a missing file renders the empty/text fallback, not a panic.
- `Image::error`/`is_ready` handling: an undecodable file shows the fallback and logs nothing
  to the user.
- off-screen animation pause is Rune behaviour — assert only what the framework exposes, then
  document the finding in the `rune` skill (do not build a timer of your own).
- headless decode: determine how a test observes a decoded image (frames vs `Image::wait`)
  and record the working recipe in the `rune` skill.
- `HOME=/tmp/opencode/gif-home target/debug/gif-search --scene home --snap … --tree /tmp/t.json`
  shows real thumbnails; put `--tree` last with its path (the flag eats the next token).

---

## Task 4 — startup scan and library-backed home screen

**Files:** `src/library/mod.rs`, `src/app.rs`, `tests/library_scan.rs`, `tests/ui_home.rs`

- Open/scan the library during startup, after config: register media files missing from the
  manifest (mtime, newest first), ignore undecodable ones, drop entries whose file vanished.
- Detection by magic bytes (GIF/WebP/PNG/JPEG), no `magick` call to decide.
- Home grid renders manifest entries in recency order with percent-encoded `file://` paths.

**Tests first (`StartOptions` + temp dir; no real home):**
- empty library → empty item list, grid focused, hints visible.
- home launches with the **grid** focused and the search box unfocused: the configured movement
  binding moves the selection, and typing letters does not filter or enter text.
- `focus_search` focuses the field and selects its text; Escape there returns to the grid,
  keeps focus off the field and leaves the filter applied.
- Enter in the field still starts the Klipy search (focus handoff unchanged).
- a `.gif` copied in outside the app appears at the front after startup.
- GIF and WebP of one id are two independent entries/cells.
- a zero-byte `.gif` and a random `.bin` are ignored.
- a manifest entry whose file was deleted is dropped.
- ordering is recency; equal timestamps break deterministically by filename.
- `file://` URL is percent-encoded for `~/Seafile/My Gifs` style paths.
- the grid is fed by the library: one more manifest entry → one more cell (assert via
  `rt.elements()`), not by a fixture injected into state.
- selection clamps after a restart/filter shrinks the list.

---

## Task 5 — clipboard

**Files:** `src/clipboard.rs`, `tests/clipboard.rs`

`trait Clipboard { fn copy_file(&self, path: &Path) -> Result<(), ClipboardError> }`;
`SystemClipboard` uses the platform/session already modelled by `requirements::Env`;
`FakeClipboard` records calls for app tests. Process spawning goes through an injectable
runner (`CommandRunner`) so tests never execute `wl-copy`/`xclip`/`osascript`.

- Wayland: `wl-copy --type text/uri-list`, payload on stdin.
- X11: `xclip -selection clipboard -t text/uri-list -i`.
- macOS: `osascript` with a `POSIX file` URL.
- Payload: one `file://` URI, newline-terminated, percent-encoded.

**Tests first:**
- payload for a path with a space is the percent-encoded `file://` URI plus one newline
  (derive the expected URI from the path, not a copied literal).
- `#`, `?`, `&`, `;`, `$`, quotes and a newline in a filename cannot inject arguments or
  shell syntax (assert the exact argv/stdin the runner received).
- Wayland session → `wl-copy` with the uri-list type; X11 session → `xclip` with
  `-t text/uri-list`; both set → Wayland wins; macOS → `osascript` and no external tool.
- tool missing → an error naming the tool; non-zero exit → an error carrying stderr; neither
  panics.
- app-level tests get a `FakeClipboard` so the file path handed over is assertable.

---

## Task 6 — fetch, save, compress a GIF

**Files:** `src/library/mod.rs`, `src/imaging.rs`, `tests/library_save.rs`

- `save_gif(result)`: download the `copy` tier (`md`, falling back to `sm`), write to a temp
  file inside the library dir, compress when over `MAX_GIF_BYTES`, rename into place, add the
  manifest entry at the front.
- Compression runs `magick <in> -coalesce -fuzz {FUZZ}% -layers Optimize -resize
  {WIDTH}x> -colors {COLORS} +dither <out>`, once, on first save only.
- `magick` failure, timeout, or a larger/empty output → keep the original bytes.

**Tests first (fake source, fake `CommandRunner`):**
- the `copy` tier URL is the one fetched, and a small file is stored byte-identical without
  invoking `magick`.
- a file over the threshold invokes the runner exactly once with the documented argument
  list, built from the production constants.
- runner failure, larger output, empty output, and timeout each keep the original bytes and
  still complete the save.
- the new entry lands at the front with title, dimensions and `kind`.
- a download failure leaves the manifest and directory unchanged and surfaces a readable
  error.
- no temp files survive any failure path.
- re-saving an id already registered does not duplicate the entry or re-download.

---

## Task 7 — copy actions

**Files:** `src/app.rs`, `tests/ui_copy.rs`

Wire `copy` (Enter) and `copy_once` (Ctrl+Enter) through the configured bindings, not
hard-coded keys. `copy` saves to the library and copies; `copy_once` writes to the copy-once
temp dir, never the library or manifest. Both status then close on success.

**Tests first (FakeSource, FakeClipboard, FakeRunner, temp library):**
- Enter on a result: status goes `Copying GIF…` → `GIF copied`, clipboard receives exactly
  one call with a file inside the library, and close is requested (assert the state flag, as
  in phase 1).
- Enter on an already-library item: zero source calls, instant copy, entry bumped to front.
- Ctrl+Enter: the copied path is under the copy-once temp dir, library + manifest unchanged,
  status `GIF copied · not saved`.
- Ctrl+Enter on an already-library item behaves like a normal copy.
- download failure → readable footer error, no close, selection intact.
- clipboard failure → footer names the tool, no close, no orphan temp file.
- `magick` failure still copies the uncompressed file.
- status reverts to hints after its timeout (advance frames; read `footer-hints`).
- status strings come from `app::STATUS_*`, not literals in the test.

---

## Task 8 — first-frame WebP copies

**Files:** `src/imaging.rs`, `src/app.rs`, `tests/ui_copy_image.rs`

`copy_image` (Shift+Enter) and `copy_image_once` (Ctrl+Shift+Enter): first frame → lossy
WebP at `WEBP_QUALITY`, native size (no resize), via `magick <in>[0] -quality {Q} <out>.webp`.

**Tests first:**
- the runner receives the first-frame selector and the quality flag, and no resize argument.
- the entry is `kind: Webp` and coexists with the GIF entry of the same id; both cells render.
- copy-once image stays in the temp dir.
- `magick` failure → `Could not create image`, no close, no manifest entry, no temp leftover.
- statuses are `Creating image…`, `Image copied`, `Image copied · not saved` (constants).
- an already-cached WebP copies with zero source calls.

---

## Task 9 — manual pass, README, skill notes

- By hand with a real key on this machine: search, Enter (paste into a real app — verify an
  animated file, not a still), Ctrl+Enter, Shift+Enter, restart (library survives), point
  `library_path` at `~/Seafile/Pictures/gifs`, restart, confirm both directions.
- Headless checks with `HOME=/tmp/opencode/gif-home`, `--snap` looked at, `--tree` inspected.
- README: library location + `library_path`, requirements, `just` commands.
- Skills updated: image/`ImageCache` recipe, worker/frame timing in tests, anything the
  manifest scan taught, any new `no_duplicated_defaults` interaction.

---

## Test inventory (phase 2)

| Area | Kind | Where |
| --- | --- | --- |
| library path expand/validate/create | integration | `tests/library_paths.rs` |
| manifest round-trip/atomicity/recency/sanitise/collisions | integration | `tests/manifest.rs` |
| image cells, fit, decode timing | headless | `tests/ui_images.rs` |
| startup scan, `file://`, home grid | integration + headless | `tests/library_scan.rs`, `tests/ui_home.rs` |
| uri-list payload, backend choice, failures | integration (fake runner) | `tests/clipboard.rs` |
| GIF save + compression rules | integration (fake source/runner) | `tests/library_save.rs` |
| copy / copy-once wiring | headless | `tests/ui_copy.rs` |
| first-frame WebP | headless + integration | `tests/ui_copy_image.rs` |

Rules that apply to every file above: no network, no display server, no real
`~/.config`/`~/.local/state`/`~/.local/share`, no real `wl-copy`/`xclip`/`osascript`/`magick`.
Inject the directory, config path, env, `GifSource`, `Clipboard`, `CommandRunner`, and
time. Fixtures go in `tests/fixtures/` and stay small.

## Not in phase 2

- Import screen (drop zone, previews, progress bar) — phase 3.
- Delete / pending-delete state — phase 3.
- Scroll-offset preservation and any animation polish beyond Rune's default behaviour.
- macOS packaging beyond the clipboard backend.

## Definition of done

1. Tasks 1–9 complete, one commit each, each with its regression tests.
2. `just lint && just test` green, and `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline`
   passes.
3. No test repeats a production default (`tests/no_duplicated_defaults.rs` is live and
   passing); no colour literal outside `src/theme/palette.rs`.
4. A copied GIF pastes as an animated file into a real app; image copies paste as WebP.
5. Library survives a restart, including a custom `library_path` in a synced folder.
6. `rune` and `testing` skills updated with every phase-2 discovery.
