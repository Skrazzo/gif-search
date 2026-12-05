# Phase 4 — work order

Read [`docs/spec.md`](spec.md) first (product truth; do not edit without approval). Then the
`rune` and `testing` skills. Phase 3 is merged (`a7b95a7`).

Phase 4 is the final polish and verification pass: the five tasks below plus the bugs from the
project notes (`Obsidian/Personal/Projects/Gif-search.md`, “Found bugs” and “Polish”). Extra
features (GIF rename, view sizes) are out of scope; they go on a branch after the rewrite merges.

Decisions below come from the grill session. **SPEC** marks a change to `spec.md` that is
approved here and must be applied in the same commit that implements it.

## Ground rules

- TDD: failing test first, confirm the failure reason, implement, then `just lint && just test`.
- Every bug fix starts from a regression test named after the user-visible outcome.
- Test behaviour, never duplicate production data (`tests/no_duplicated_defaults.rs`).
- One task per commit (`phase 4: <task>`); stage explicit paths.
- Add nothing that already exists. No new crate except `cargo-mutants` (dev tool only, see T5).
- Update the doc that owns each fact in the same commit; Rune and test findings go in the skills.

## Escape model (applies to B1 and the footer)

| Where you are | Escape does |
| --- | --- |
| Search input focused (library filter or Klipy query) | Focus moves to the grid. Text is kept. |
| Klipy search results, grid focused | Back to the home library, full list shown. |
| Home library, grid focused | Quit the app. |

From a Klipy query in the input, quitting takes three Escapes: input → results → home → quit.

## Bugs (from the notes)

### B1 — Escape clears the filter

**Cause:** `src/app.rs`, the search field's `on_input_key` (around line 1207). Escape sets
`state.query = TextEdit::new("")`, switches to `Mode::Home`, and refreshes the library. Test
`tests/ui_home.rs` (“Escape clears the query”, ~line 270) enshrines this and must change.

**Fix:** implement the escape model above.
- Input focused, Escape: `tx.focus("grid")`; query and filter kept.
- Results grid, Escape: `Mode::Home`, query cleared, `refresh_home`, focus on the grid.
- Home grid, Escape: quit (already the case).

**SPEC:** lines 182, 189, 276 are reconciled to this model in the same commit.

**Tests first:** filter “cat”, Escape → grid focused, filter still “cat”, only matches shown.
Klipy results, Escape → home with full library, focus on grid. Home grid, Escape → quit.
Three Escapes from a Klipy query input reach a quit request.

### B2 — Thumbnails crop, then letterbox

**Cause:** `src/ui/grid.rs` `cell()`. While `image.size()` is unknown the element is the full
`image_box()` with `SurfaceFit::Fill` (cover, crops). After the size is known the element is
resized to the aspect-fit box, so the visible result changes to contain.

**Fix:** always `SurfaceFit::Fit` inside the fixed `image_box()`. Remove the size-dependent
resize and `fit()` if nothing else uses them (check `tests/ui_images.rs`). Letterbox background
is transparent, so the cell `surface` colour shows through. No new colour role.

**Tests first:** portrait, square and wide fixtures each give an image element with the full
`image_box()` rect and `SurfaceFit::Fit`, before and after decode.

### B3 — Decoded GIFs are re-decoded after scrolling

**Cause:** Rune's `ImageCache` keeps only `Weak` handles (`rune-image/src/cache.rs`:
`entries: Mutex<HashMap<ImageId, Weak<State>>>`). When the last `Image` handle drops, the decode
is freed. In `src/ui/media.rs`:
- still frames are kept in `stills` (a 64-entry `Fifo`), so they survive;
- the animated path (`local_image`, the selected cell and import previews) calls `cache.file(..)`
  and keeps no handle, so it decodes again each time;
- remote search thumbnails call `cache.load(bytes)` every frame and keep no handle.

**Fix:** a bounded LRU of `Image` handles for animated decodes and remote thumbnails, keyed by
path/URL and scale, with the same stamp check used for stills. Bound: **128 MiB of decoded
pixels**, measured with `Image::decoded_bytes()`, least recently used evicted first. Only items
that were visible are kept.

**Tests first:** a 200-entry library scrolled down and back up requests each decode once (use
`requested()` and a decode counter in `media.rs`). A budget test inserts past 128 MiB and asserts
the total stays under it.

### B4 — No loading indicator

**Outcome:** every visible cell whose media has not arrived shows a semi-circle spinner in its
centre. When the media lands, the spinner is replaced by the GIF.

**Rune facts (verified at pin `4f424e3`):** no spinner element. Usable pieces: `canvas(Shape)`
and `canvas_with` (`el.rs` ~535) for drawing an arc; `rotate(..)` and `rotate_motion(..)`
(`el/visuals/motion.rs` ~43) for turning it. Whether a `rotate_motion` can loop forever is not
verified: check the motion API before writing the spinner. If it cannot loop, a repeating
`Tx` tick is the fallback, but the spinner must stop once the cell is off-screen (T4).

**Colour:** the arc uses `colors.accent`; the track (if any) uses `colors.muted`.

**Tests first:** a cell with pending media exposes the spinner element with its key; when bytes
land the spinner is gone and the image element is present. A failed thumbnail shows the title
fallback, not a spinner.

### B5 — Remove “Choose files”

**Changes:** remove the button, the `tx.open_file` call and `FileDialogOptions` import in
`src/ui/import.rs` (~line 63); the picker tests in `tests/ui_import.rs` (~lines 151, 418); the
picker notes in `.opencode/skills/rune/SKILL.md` (~line 404) and `.opencode/skills/testing/SKILL.md`
(~line 234); the README mention (line 73). Keep the drop zone and its tests.

**SPEC:** line 254 changes from “a drop zone … and a Choose files button” to drop zone only.
Import is drag-and-drop only; README says so.

**Tests first:** the import screen has no `import-choose` element and the drop zone still accepts
files.

## Tasks

### T1 — Scroll-offset preservation

**Spec:** “Rebuilding the grid preserves the previous scroll offset where possible.”

**Decided behaviour:**

| Event | Scroll |
| --- | --- |
| Filter change | kept, clamped to the shorter list |
| Escape from input to grid | kept |
| Going home from Klipy results | reset to top |
| New Klipy search | reset to top |
| Import finished | reset to top (new items first) |
| Delete | kept (already true) |

**Current code** (`src/app.rs`): `start_search` (~line 508), `poll` clear path (~890), the input
Escape handler (~1214), `finish_import` (~1017) all reset `scroll_y` to 0. The new table keeps
the filter and Escape-to-grid paths, and resets the other three.

No test asserts preservation today, and whether Rune keeps an offset when the same key is rebuilt
with fewer children is unverified. Measure first, then fix.

**Tests first (headless):** scroll the library to row N, delete an item → offset kept; filter
that shrinks the list → offset clamped to the last valid row; Escape to grid → offset kept;
new search → offset 0.

### T2 — macOS packaging

**Gaps:**
- `just install` (`justfile`) writes `~/.local/bin/gif` and a Linux `.desktop` file. Neither
  applies on macOS.
- `src/main.rs` does not call `rune::prewarm_gpu()`. The `rune` skill says macOS must call it
  first in `main`.
- Nothing has been built or run on macOS yet. You have a Mac, so this is testable by hand.

**Decided:** on macOS, `just install` installs both:
1. the `gif` command in `~/.local/bin` (same as Linux);
2. `~/Applications/gif-search.app`, an app bundle (`Contents/MacOS/gif`, `Contents/Info.plist`)
   so Spotlight and Launchpad find it.

On Linux nothing changes. The recipe branches on `uname -s` inside `justfile`. `just uninstall`
removes the bundle too.

**SPEC:** the Done line (“`just install` produces a working `gif` command and desktop entry”)
gains “on macOS, an app bundle”. Platform targets stay Linux and macOS.

**Tests first:** a pure function writes the Info.plist text into a temp dir and is tested on
any OS (bundle id, executable name, version from `CARGO_PKG_VERSION`). `prewarm_gpu` is called
before `rune::run` on macOS (structural test or review).

**Manual (you, on the Mac):** `just install`, launch from Spotlight, search and copy, paste into
an app and confirm the GIF is animated, `just uninstall` removes both.

### T3 — Delete failures are silent

**Cause:**
- `src/app.rs` `handle_delete`: `let _ = library.delete(&id, kind);` discards the error.
- `src/library/mod.rs` `delete`: removes the manifest entry from memory **before** deleting the
  file and saving the manifest. A failed save leaves memory and disk out of step: the grid drops
  the item, and it comes back on next launch.

**Decided:** a failed delete keeps the item in the grid and shows an error in the footer for the
normal status time. Disk and manifest are left unchanged.

**Fix:** delete the file, then save the manifest, then update memory. On error, no change to
memory, set status `Could not delete: <reason>` (new `STATUS_*` constant). A file already
missing counts as deleted.

**Tests first (temp dir; make the manifest or directory read-only in the test):** the status shows
the error; the item is still in `visible_items()`; the file and manifest on disk are unchanged.
A missing file is treated as deleted.

### T4 — Off-screen animations must not run

**Spec:** “Off-screen cells pause their animation; scrolling resumes them.”

**Current state:** media is requested only for the visible window (`media::window`). Rune plays
an animation only while an element draws it. The selected library cell animates; other library
cells are stills. Search thumbnails are animated decodes requested only in the window.

**Gap:** inferred, not tested. Rune may keep drawing or decoding elements that scrolled out.

**Plan:** measure first. Headless test: scroll a 200-result page out of view and assert no
animated decode is requested for off-screen cells. Then check idle frames with `--trace` or a
frame counter. Fix only if the measurement shows a problem. Record the result in the `rune` skill
either way. The spinner (B4) must also stop when off-screen.

### T5 — Final verification

From the note's “Test as final app”:

- **Docs:** README and `docs/keybinds.md` cover configuration, compression, import, delete and
  `library_path`. Check each claim against the code.
- **Colours:** the linter covers source literals. Add a headless check that every colour role on
  home, search, import, modal and footer comes from the config (change one role, see it in the
  frame).
- **Keybinds:** every action rebinds from the config and the footer and hints follow (check each
  action once, not only defaults).
- **Mutation testing:** `cargo-mutants` approved as a dev tool. Install with `cargo install
  cargo-mutants` and run it ad hoc on the `src/` modules. It is **not** added to `just lint` or
  the pre-commit hook. Record the surviving mutants in the commit message and fix the tests that
  matter.
- **Real run with a real key:** search, copy (paste into a real app; the file must be animated),
  import (drop, with and without compress), delete, restart, `library_path` in a synced folder.
- **Startup smoothness and idle CPU** with the real library.
- **`HOME=/tmp/opencode/gif-home`:** `--snap` and `--tree` inspected.
- Skills updated with every phase-4 finding.

### T6 — Keybinds bar (polish, in phase 4)

The footer shows only the bindings that apply on the current screen, styled for quick scanning.

**Per screen (decided):**

| Screen | Footer shows |
| --- | --- |
| Home library | move, copy, copy once, copy image, copy image once, delete, import, search, quit |
| Klipy results | move, copy, copy once, copy image, copy image once, search, quit (no delete) |
| Import | quit (Esc) only |

Delete is hidden on Klipy results because it is refused there.

**Style (decided):** each keybind in square brackets in the `accent` colour, followed by the
description in `muted`. Example: `[Ctrl+D] delete`. Platform symbols still apply on macOS
(`[⌃D] delete`). Descriptions stay as they are now.

**SPEC:** lines 171 (footer lists configured keybindings), 278 (key hints) and the footer
description change to “the footer shows the bindings for the current screen, in brackets and
accent colour”.

**Tests first:** on home the footer contains the bracketed text for each home binding; on Klipy
results the delete binding is absent; on import only quit is present; the binding text comes from
the configured keybinds (change `copy` and the footer changes), not a literal.

### Scope note

Import has no configurable keybinds (decided: mouse only). Its footer is quit-only. No new
configurable actions are added.

## Definition of done

1. B1–B5, T1–T6 complete, one commit each, each with its regression test.
2. `just lint && just test` green; `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline` passes.
3. Every “Found bugs” item in the note checked off, with the test that proves it.
4. Spec changes applied with their commits: lines 182, 189, 254, 276, the footer lines (171,
   278) and the macOS Done line.
5. README and both skills updated; no mention of the removed picker.
6. Manual checks done on Linux and on your Mac.
