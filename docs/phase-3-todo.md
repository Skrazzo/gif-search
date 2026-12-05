# Phase 3 — work order

Read [`docs/spec.md`](spec.md) first (product truth, do not edit). Then the `rune` and
`testing` skills. This phase finishes the remaining features and fixes two regressions
against the old app.

Phase 2 is merged (`424eb5b`). Phase 3 covers: **launch focus bug → startup decode cost →
import → delete**, then the manual pass. Polish (scroll-offset preservation, macOS
packaging) is phase 4.

## Ground rules

Same as phase 2, plus the rules added to `AGENTS.md`:

- TDD: failing test first, confirm the failure reason, implement, then
  `just lint && just test` before the commit (the hook runs that gate).
- Test behaviour, never duplicate production data; derive from the production constants
  (`grid::*`, `library::*`, `imaging::*`, `app::STATUS_*`, `WINDOW_SIZE`,
  `palette::DEFAULTS`, `keybinds::DEFAULTS`). Add a constant to production rather than
  hard-coding a number or message in a test.
- Every bug fix starts from a regression test named after the user-visible outcome.
- One task per commit (`phase 3: <task>`); stage explicit paths.
- **Add nothing that already exists.** Search before adding a name. No forwarders, no
  one-caller abstractions, no options nobody sets.
- Update the doc that owns each fact, in the same commit: behaviour → `spec.md` (ask
  first), recipe → `justfile` comment, Rune/test findings → the skills, setup → `README`.
- No new crate without asking. Everything here is possible with `rune`, `magick`, and the
  existing helpers.

## Reuse (do not re-implement)

`app::start(StartOptions { .. })` / `AppState` / `Mode` / `poll` / `on_key` / `view`;
`library::{Library, save_gif, save_webp, temp_path, sniff, safe_stem, file_url, write_atomic}`;
`library::manifest::{Entry, Kind, Source, Manifest}`; `imaging::{compress_gif,
first_frame_webp, MAGICK_TIMEOUT}`; `command::CommandRunner`; `clipboard::Clipboard`;
`ui::modal`; `ui::grid::{cell_key, local_image, image_box, columns, CELL_*}`;
`ui::footer::{hints, view}`; `tests/no_duplicated_defaults.rs`.

Verified Rune APIs for this phase (confirm at the pin, then extend the `rune` skill):
`El::on_drop_files`, `El::accepts_files`, `RT::drop_files(paths, at)` in tests,
`Tx::open_file(FileDialogOptions, |s, result, tx| ..)` (single file; native via portal/rfd,
scriptable headless), `El::on_scroll_offset(|ScrollPos| ..)` for the scroll position.

---

## Task 1 — launch focus (bug)

The home screen still comes up with the search box focused, contradicting
[spec.md](../docs/spec.md) ("On launch the grid has focus…"). `poll` requests grid focus
(`app.rs::initial_focus`), yet the field wins.

**Test first:** a headless launch with library items asserts
`rt.presented_focus_key() != Some("search")` and that the configured movement binding moves
the selection. Second case: empty library → focus is not `"search"` either. Third: `/`
focuses the field and selects its text; Escape returns focus to the grid.

Then find the actual cause (focus request ordering vs. field mount; a later
`tx.focus("search")`; default-button routing) before changing anything. Fix the cause, not
the symptom. Record the ordering rule in the `rune` skill.

---

## Task 2 — screen cost: decode and download only what is visible

Two separate costs, same fix shape — the grid renders media for every item instead of for
what is on screen:

1. **Library items:** every cell attaches an `ImageCache` image, so Rune decodes **all
   frames at full resolution, with mip chains, for every item** before the first frame is
   useful.
2. **Search results:** `apply_page` downloads every `sm` thumbnail of the page
   synchronously (`app.rs`, comment "bring the `sm` thumbnails down with the same source"),
   so a 50-item page does 50 serial HTTP requests before anything paints.

The old app only decoded/fetched what was on screen.

- **One media path, not two.** Put the logic in a single module (`src/ui/media.rs`) and have
  both screens use it: the home grid and the search grid. Nothing outside that module may
  call `ImageCache::file`, `cache.load(..)`, or drive decode/animation itself. Suggested
  shape:
  - `media::window(viewport_h, scroll_y, rows) -> Range<usize>` — visible rows plus one
    overscan row, derived from `CELL_HEIGHT`/`GUTTER`;
  - a `media::Media` (or free functions) owning the `ImageCache`, the bounded remote-bytes
    cache, the in-flight request slot, and returning either an image handle or `None` for
    the title fallback;
  - `AppState` holds one instance, created in `setup`, shared by every screen that shows
    media (phase 3's import previews reuse it, they do not build a second one).
- Add `tests/single_media_path.rs`: walk `src/**/*.rs` and fail when `ImageCache::file`,
  `cache.load(`, `.file(` on a cache, or `on_scroll_offset` appear outside
  `src/ui/media.rs` (one exact exemption, same style as the colour linter). Prove it is
  live by adding a stray `cache.file(..)` to `src/app.rs`, watching it fail, then removing
  it. This is what stops a future screen from reintroducing eager decoding.
- Track the real scroll offset from the grid's scroll viewport and store it in state; render
  media only for indices inside the window, and the title-only fallback for the rest. Cells
  outside the window must not decode and must not trigger a thumbnail fetch.
- Remote thumbnails: fetch lazily per visible cell, at most one request in flight, cache the
  bytes by URL (bounded), and drop `apply_page`'s eager download loop entirely. A failed
  thumbnail leaves the title fallback; it never fails the page.
- Keep the window stable while scrolling within a row, so a crawl does not re-decode or
  re-fetch.
- Measure before/after: a synthetic library of ~200 GIFs, `time target/debug/gif-search
  --scene home --snap /tmp/p3.png`, and a search page with 50 results (fake source counting
  `download` calls), plus a decode counter you can assert on.

**Tests first:**
- `window()` unit cases: top of list, mid-scroll, last page, viewport shorter than a row,
  zero items (derive expected indices from `CELL_HEIGHT`/`GUTTER`, not literals).
- `single_media_path` structural test passes on the real tree and flags a planted duplicate.
- headless: a 200-entry library renders images for the visible window only — assert the
  number of items that received an image is bounded by the window size, and that
  scrolling one row admits the next row and drops the first.
- no image handles are requested for off-screen items (wrap the cache request in a
  counter used by tests, or expose the set of decoded keys).
- a search page with 50 results downloads only the visible window's thumbnails (fake source
  counts `download` calls), and the rest arrive as the window moves.
- a failing thumbnail request leaves that cell's title fallback and does not abort the page
  or produce a status error.
- `--snap` before/after: first screen still shows thumbnails, not placeholders, for library
  and search.
- Record the measured startup delta and the search-page request count in the commit message
  (numbers, not adjectives).

---

## Task 3 — import screen (UI)

`Mode::Import` replaces the grid (spec: Import). No modal; the footer keeps hints, and Esc
returns to the previous view.

- Content: a drop zone (`El::on_drop_files` + `accepts_files` for GIF/WebP/PNG/JPEG), a
  "Choose files" button (`Tx::open_file` with an image filter; it is single-file, so each
  click adds one file and the drop zone covers multi-file), a preview list (thumbnail +
  filename), a "Compress" checkbox (checked by default) and an "Import" button with a
  progress bar beside it.
- State: selected files, `compress` flag, `import_progress: Option<(u32, u32)>`,
  `import_skipped: u32`, `import_running: bool`, and the return target.
- Esc cancels and returns to the previous view without importing; while running it does
  nothing (or asks to cancel — pick one and state it in the commit).
- **Previews are lazy and share the media path.** Dropping 200 files must not decode 200
  images. Reuse `ui::media` from task 2 (window, bytes cache, image handles) — do not add a
  second window, cache, or decode call site; `tests/single_media_path.rs` enforces this. A
  very large batch is still accepted — only the visible previews decode.

**Tests first (headless):**
- opening import replaces the grid (grid key absent, drop zone present) and keeps the footer.
- `rt.drop_files(paths, ..)` on the zone adds previews; an unsupported extension is rejected
  and adds nothing.
- the checkbox starts checked and toggles through the real binding/click.
- Preview images resolve for real GIF/WebP/PNG fixtures in the temp dir.
- a 200-file drop decodes only the visible preview window (counter assertion), and scrolling
  the list admits the next previews.
- Esc returns to the previous view and imports nothing (assert the library is untouched).
- Choosing files twice accumulates rather than replaces.
- A long file list stays inside the frame (bounded, scrollable list).

---

## Task 4 — import pipeline

Process files in the background-safe way used by search/copy: queue the batch, advance one
file per `poll` tick so the progress bar paints, then finish.

- GIF: copied as-is unless `compress` and size > `MAX_GIF_BYTES` → `imaging::compress_gif`.
- WebP: copied as-is. PNG/JPEG: `imaging::first_frame_webp` at native size.
- Originals are never modified or deleted. Name collisions get the numeric suffix.
- Undecodable/unsupported files are skipped and counted; failures never abort the batch.
- Entries are added at the front; on completion the app returns to the home screen with
  them first.

**Tests first (temp dirs, fake `CommandRunner`):**
- GIF ≤ threshold with compress on → byte-identical file, no `magick` call.
- GIF > threshold → one compress call; imports the compressed result.
- PNG/JPEG → `.webp` entry with `kind: Webp` at native size, original still present.
- a file that fails to sniff / fails conversion → skipped, counted, batch continues.
- two files with the same name → `-1` suffix, nothing overwritten.
- progress reports `(done, total)` after each file and the footer shows the progress text;
  a single-file batch finishes without leaving a stale progress state.
- originals keep their bytes and mtime; the library contains only copies.
- completion returns to the home screen with the imported entries first.

---

## Task 5 — delete

- `delete` (configured binding) on a library item arms for `DELETE_ARM_SECONDS` (2): danger
  border on the cell plus an armed hint in the footer naming the binding.
- Second press deletes that variant (file + manifest entry) and refreshes the home grid at
  the same index (clamped to the new length).
- Any other key or the timeout cancels; the border and hint revert.
- On a search result, delete is refused with the "cached items only" status for its timeout.
- Deleting one variant leaves the other; the app stays on home afterwards.

**Tests first (headless + temp library):**
- first press changes nothing on disk, sets the armed state, and renders the danger border
  (assert `ElementInfo` border/colour is the danger role while armed).
- second press removes exactly one file + entry; the other variant survives; selection index
  is preserved (clamped).
- any movement key cancels; wait past the timeout cancels.
- delete on a search result touches nothing and shows the refusal status.
- statuses come from `app::STATUS_*` constants; the armed hint renders the configured
  binding, not a hard-coded key name.

---

## Task 6 — manual pass, README, skills

- Real run: import a batch of GIFs and PNGs via drop and picker, with and without compress;
  confirm originals untouched, new items first, restart keeps them; delete one and confirm
  disk + grid; Esc paths.
- Startup smoothness: with the real library, confirm the first screen is responsive and CPU
  settles when idle (no animation churn off-screen).
- `HOME=/tmp/opencode/gif-home` headless checks: `--snap` opened, `--tree /tmp/t.json`.
- README: import/delete usage if it is not obvious from the app; keep it to setup-level facts.
- Skills: focus ordering, scroll-offset/dirty-commit trick, `on_drop_files` +
  `drop_files` test recipe, file-dialog scripting, decode-window pattern, anything else found.

---

## Not in phase 3

- Scroll-offset preservation across grid rebuilds, macOS packaging, Windows.
- Editing existing library items, bulk selection, multi-delete.
- A second import mechanism (no terminal file managers, no kitty/yazi).

## Definition of done

1. Tasks 1–6 complete, one commit each, each with its regression tests.
2. `just lint && just test` green; `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline`
   passes.
3. Launch focus is the grid; `/` and Escape behave as in the spec.
4. No screen decodes or fetches off-screen media: 200-GIF library, 50-result search page,
   and a 200-file import preview each touch only the visible window (numbers in the commit),
   and `tests/single_media_path.rs` proves there is exactly one decode path.
5. Import and delete match the spec, originals untouched, manifest consistent after a restart.
6. `rune` and `testing` skills updated with phase-3 findings.
