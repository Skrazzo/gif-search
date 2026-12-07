---
name: Testing
description: Use when writing, changing, or running tests in this project. Covers test layout, commands, fixtures, and the no-network/no-display/no-real-home rules.
---

# Testing

## HARD RULE: test behaviour, never duplicated data

Never copy production data into a test. Defaults — keybindings, colours, sizes, labels,
messages — have exactly one source of truth: the production constant or config the app
actually reads. A test that repeats that data breaks whenever the default changes, so it
proves nothing and rots.

- Derive expectations from the real source: iterate `Action::ALL`, `Keybinds::default()` or
  `keybinds::DEFAULTS` instead of a hand-written `[(Action::Copy, ["Enter"]), …]` table.
- Test outcomes: that the app recognises a binding, moves the selection, focuses a field or
  copies — not that one literal string equals another literal string.
- When a transformation is under test (for example `Combo::render_on`), pass an explicit
  input and assert the transform; never reach into the defaults for the input.
- "Pointless" tests that only restate a getter or a constant should be deleted, not kept.

## Every bug or review issue gets a regression test

Write a failing test that reproduces the reported issue before the fix, confirm it fails for
the right reason, implement the fix, and keep the test forever. Name it after the
user-visible outcome ("`/` focuses the search field", "hovering a pressable control shows the
pointer cursor"), not after the implementation.

## A test counts only if it fails when the behaviour breaks

A passing test proves nothing until you have seen it fail for the right reason. Write every
test against that standard:

- **Break it once.** Before trusting a new test, delete or disable the line it guards (or
  revert the fix) and watch it fail. If it still passes, the test is wrong, not the code.
- **The setup must create the condition.** If two inputs must collide, assert
  `assert_eq!(safe_stem(a), safe_stem(b))` first. If a cleanup path is under test, the
  injected failure must come *after* the side effect: the fake writer writes the temp file,
  then returns the error. A failure injected before anything exists makes "nothing left
  behind" pass trivially.
- **Assert exact values.** When the expected value is known, use `assert_eq!`. Use
  `contains`, `is_ok`, `is_some` or `len() > 0` only when the exact value is genuinely
  unknowable, and say why in the message.
- **Verify persistence from disk.** Reopen (`Library::open`, `Manifest::load`) and compare.
  The in-memory object that did the write cannot prove it was saved.
- **Precision needs a near miss.** A test that "only X changes" includes a neighbour that
  must not change: same id with the other `Kind`, the adjacent index, the first and last
  element.
- **Every error branch that protects data gets a test:** failed write, failed rename,
  rollback after a later step fails, pre-existing file not overwritten. Assert both the error
  and that the prior state is byte-for-byte unchanged.
- **Boundaries for anything untrusted:** paths and ids cover `..`, `.`, empty, absolute
  (`/etc/passwd`), separators (`/`, `\`), repeated separators and unicode, and assert that
  nothing was written outside the target directory.
- **One behaviour per test, and the name says which.** If the assertions don't check what
  the name promises, rename the test or fix the assertions.
- **Helpers keep tests readable.** When a call with more than three arguments repeats, add a
  local helper with defaults, so each test reads as its scenario and the one value that
  matters stands out.
- **Rules here are claims.** Before adding a rule to this skill that says how inputs
  behave ("these two ids collide"), run it. A wrong rule is copied by every later agent.

## Mutation check

`cargo mutants` mutates code and reports mutants no test caught
(`cargo install --locked cargo-mutants`). Scope it to your change by writing the diff to a
file (cargo-mutants 27 does not read `--in-diff -` from stdin):

```sh
git diff main -- src > /tmp/review.diff
cargo mutants --in-diff /tmp/review.diff
```

Read `mutants.out/missed.txt`. (`/mutants.out` is gitignored; it is never committed.)

- Every missed mutant is a gap to close, or an equivalent mutant (no observable change)
  with a one-line reason.
- Binary `main` functions are unobservable to `cargo test`; keep them thin over tested library
  functions and record `replace main with ()` as a designed survivor. A test that derives a bound
  from the production constant (the 128 MiB decode budget) cannot catch a mutated constant —
  only the eviction behaviour at whatever the bound is. Boundary `>` versus `>=`, and a sign
  flip in a symmetric shape, are often genuine equivalents; say why.
- It replaces whole function bodies and swaps operators. It never deletes single
  statements, so cleanup, rollback and `save` calls inside a function still need a hand
  check: delete the line and run the test.
- `/review-commit <sha>` runs the full review: mutants, a test and spec review, and a
  targeted code pass.

## Property tests

Invariants the code relies on without stating them are checked with `proptest` (dev-dependency):
cross-module ones in `tests/properties.rs`, private helpers in their module's `#[cfg(test)]`.

- `library_operations_keep_every_invariant` is model-based: random add/rename/delete/bump/reopen
  sequences, checked after every step against the directory, the reopened manifest and a model of
  each entry's bytes in recency order. Extend `Op` when the library gains an operation.
- Random sampling misses rare values: `any::<char>()` practically never yields `←`, so the
  macOS glyph collision went unseen at 1,000 cases. Over a small domain, enumerate instead
  (`all_combos()` × `all_events()`, every half-point grid width, every byte of each hex channel) — that is a
  proof over that domain, not a sample.
- Generators lean towards collisions: tiny alphabets (`[ab./_ -]{0,5}`), `..`, absolute paths,
  over-long names.
- Prove a property is live before trusting it: plant a failing assert or mutate the code; a
  property that passes against a mutant needs a sharper claim.
- A failure prints `minimal failing input`; turn a real bug into a fix plus a named example in
  the area test file, not a stored regression seed.

## Commands

- `just test` — `cargo test` (unit + integration).
- `just lint` — `cargo fmt --check`, `cargo clippy -- -D warnings`, then the colour
  linter test.
- `just lint && just test` — the gate; the pre-commit hook runs both. Lint must pass before every commit; the pre-commit hook runs it.
- `cargo test --test <name>` — one integration test binary while iterating.

## Layout

- `src/lib.rs` exists so integration tests can `use gif_search::app::{AppState, view}`. `main.rs`
  is a thin binary over the library; never duplicate logic in it.
- `tests/` never imports the binary, only the library crate.
- Helpers used by more than one test binary live in `tests/common/mod.rs`; add `mod common;`
  instead of copying one. `press(runtime, action, frames)` names the frames it advances.


| Kind | Where |
| --- | --- |
| Pure logic, parser details | `#[cfg(test)]` module beside the code in `src/` |
| Behaviour across modules / CLI / config files | `tests/*.rs` integration tests |
| UI behaviour | `tests/ui_*.rs` using Rune's headless `Runtime` |
| JSON/TOML fixtures | `tests/fixtures/` (committed, small) |

One integration test file per area, named after the area (`tests/config.rs`,
`tests/keybinds.rs`, `tests/klipy.rs`, `tests/ui_search.rs`, …).

## Config tests (`tests/config.rs`)

- Build a scratch file with `tempfile::tempdir()`; never touch the real home.
- Inject the environment: `Config::load_with_env(&path, &|name| ...)`; `Config::load` is only
  the thin process-env wrapper.
- Never list seeded defaults in the test. `DEFAULT_PER_PAGE`, `MIN_PER_PAGE`, `MAX_PER_PAGE`,
  `keybinds::DEFAULTS` and `palette::DEFAULTS` are the only sources:
  - compare a seeded/reloaded `Config` with `Config::default()` (plus any explicit overrides)
    instead of asserting `"per_page = 24"`, hex strings or keybind lines;
  - when the written text matters, assert the table/key names appear and format values from
    the constants (`format!("per_page = {DEFAULT_PER_PAGE}")`), never literals;
  - for clamping, assert against `MIN_PER_PAGE` / `MAX_PER_PAGE`.
- `toml_edit` preserves comments, key order and formatting through seeding; only missing
  keys are appended. A second load must not rewrite the file.
- Comparing a slice to a literal: `assert_eq!(keybinds.get(Action::Copy), ["x".to_string()].as_slice())`.
- `config::default_path()` reads the process `HOME`, so its test re-runs its own test binary
  (`current_exe()`, `--exact <name>`) with temporary `HOME`, `XDG_CONFIG_HOME`, and `APPDATA` on the child only and
  asserts the child printed `1 passed` (a filter matching nothing also exits 0). Never call
  `std::env::set_var` in a test.

## Keybinding tests (`tests/keybinds.rs`)

- Build key events directly: `KeyEvent { key: Key::Text("d".into()), mods: Mods { ctrl: true, ..Default::default() } }`.
- Never repeat the defaults. `Keybinds::default()` is the source: walk `Action::ALL`, assert
  every action has a combo, and assert each combo `matches` the event built from that combo
  (the shared `key_event(&Combo)`). That proves the app recognises its real defaults.
- Platform rendering is tested with an explicit `render_on(Platform::Linux|Mac)` on combos
  parsed in the test; do not depend on the host OS or on the defaults.
- Config errors are asserted by matching the enum variant and by checking `to_string()` names
  the offending action/token.

## Requirement tests (`tests/requirements.rs`)

- `requirements::Env` is a plain struct with injected `os`, `session`, `path`, and
  `is_executable: Box<dyn Fn(&Path) -> bool>`. Tests build one over a fake `/usr/bin`, so the
  developer's real `PATH` and filesystem are never consulted.
- Non-executable tools are modelled by returning `false` for that exact path.
- `Env::detect()` is the only reader of the real environment and is not exercised by tests.

## UI tests

- Seed or change state from the test with `rt.update(|s, _tx| …)` then `rt.frame(0.0)`;
  writing `rt.state` directly does not mark the view dirty.
- `rt.presented_focus_key()` tells which key has focus; `presented(key)` gives `[x,y,w,h]`.
- `rt.frame(dt)` runs queued handlers; after a key or click, advance a frame or two before
  asserting state.
- Cursor affordances: `rt.pointer_move(x, y); assert_eq!(rt.cursor(), Cursor::Pointer)`
  (import `rune::Cursor`). Pressable elements need an explicit `.cursor(..)`.
- Use `app::WINDOW_SIZE` for the `Runtime` viewport and bounds; never repeat `(1056.0, 720.0)`.
- Footer-hint checks derive the expected text from the configured `Keybinds` and the screen
  (`footer::hints(keybinds, footer::Screen::…)`), never from default key names. Assert a binding
  by its bracketed rendered form `format!("[{}]", combo.render())`; that is unique per action
  because duplicate bindings are a config error. On a rebound key, assert the new bracket is
  present and the default one is absent.
- Check the footer for frequent actions. In the Shortcuts panel, compare the label and rendered
  bindings as siblings in each row, including the fixed shortcuts. To test a short viewport,
  assert the last row starts clipped and scroll it into view. The base `footer-hints` colour stays
  muted, and a snapshot shows the accent spans.

## Library path tests (`tests/library_paths.rs`)

- `Config::library_path` stays `Option<String>`; `library::paths::resolve(configured, env)` does the
  expansion/validation. Tests inject `HOME`/`XDG_STATE_HOME` through the same closure style as the
  config tests and a `tempfile::tempdir()` home; never read the process environment.
- `XDG_STATE_HOME` wins over `HOME/.local/state`; the default directory name comes from
  `library::paths::DEFAULT_NAME`, not a literal.
- Unwritable-directory tests chmod to `0o555` and restore `0o755` before the tempdir drops.
  Writability is probed by creating a file, so `0o575` (others may write, the owner may not) is
  refused too; these tests assume a non-root user, as root bypasses mode bits.
  On Windows chmod does not block deletion, so failure tests hold the target open with
  `OpenOptions::new().read(true).share_mode(0)` (no `FILE_SHARE_DELETE`) for the call,
  then drop the handle before asserting bytes; `set_readonly` does not stop `remove_file`.

## Manifest tests (`tests/manifest.rs`)

- `Manifest::save_with(path, writer)` exists only so tests can inject a write failure; `save`
  delegates to it with `fs::write`. The injected writer must write the temp file and *then*
  fail, or the cleanup is never exercised. Assert the old bytes are unchanged and the
  directory holds no `*.tmp` file.
- The manifest is a JSON object (`version`, `entries`), not the old Python bare array.
  `Manifest::load` treats a missing file as empty but returns a path-naming error for corrupt
  JSON, and must never rewrite the corrupt file.
- Recency is vector order; `bump` removes and reinserts one `(id, kind)` pair so two variants of
  one id stay independent.
- Library file names come from `library::safe_stem`. Force a collision with a path id and the
  plain name it sanitises to (`a/b` → `a_b`, and `a_b` stays `a_b`), and assert
  `safe_stem(a) == safe_stem(b)` first. `a/b` and `a//b` do **not** collide (`a_b` vs
  `a__b`). Do not call add twice with the same id either; that bumps. Assert the exact
  suffixed name (`a_b-1.gif`).
- Also cover a collision with an untracked file already on disk: it must keep its bytes.

## Remote thumbnails and the media window (`tests/ui_media.rs`, `tests/ui_images.rs`)

- Native `ImageCache::url` cannot fetch. `ui::media::Media` owns the decode cache and a
  bounded URL→bytes cache: the view records at most one pending `sm` URL, `poll` calls
  `GifSource::download` for it, and the next commit paints the bytes through
  `Media::image`. A failure is
  remembered and shows the title fallback; it must not set a footer status.
- `tests/ui_media.rs` asserts laziness: after a 50-result page lands, no download happened in
  that frame; the visible window's URLs download on the following ticks (one per frame); an
  off-screen URL never appears in the recorder. Seed the media object with
  `app::setup(&mut state, Arc::new(|| {}))` in every search runtime helper, or no thumbnail
  code runs at all.
- The grid builds only rows within one window of the viewport, plus the selected row; spacers
  hold the rest of the height. A test that needs a far cell must scroll to it first
  (`tx.scroll_to_instant(key, 0.0, 1.0e6)` reaches the end). Guards:
  `a_large_library_builds_cells_only_near_the_visible_rows` and
  `the_selection_scrolls_back_into_view_after_the_grid_scrolled_far_away` (drop the selected-row
  exception in `grid::view` and it fails).
- Media window tests build a 200-file temp library and read the answer from
  `state.media.requested()` (a sorted set of `file:<path>` / `remote:<url>` keys). Compute the
  expected rows with `media::window(state.grid_viewport_h, state.scroll_y, rows)` and sort the
  expected paths — the manifest orders a freshly copied library by mtime, so filename order is
  not the grid order.
- Scroll deterministically with `rt.update(|_, tx| tx.scroll_to_instant("grid", 0.0,
  media::row_height(state.grid_width, min_side)))`, then a few frames; assert `state.scroll_y` moved, the first row's
  `-image` element is gone and the next row's is present.
- Decode mode is observable: `Media::animated_paths()` and `still_paths()` list the mode last
  requested for each library path. They are recorded during `view`, before any read lands, so
  they prove what was *requested*, not what was painted. Name such tests `…_requested_…`.
- Background reads land later, so tests must not assume a still is visible after the first
  frame. Use a bounded loop (`settle(runtime, |state| …)` or `wait_for(|| media.image(..))`)
  that panics on timeout. Never write an unbounded `loop`: a missing image then hangs the
  suite instead of failing.
- `Media::take_landed()` consumes the flag, and `Runtime::frame` calls `poll`, which consumes it
  too. To test the repaint hook, read `app::poll` through `rt.update(|s, tx| …)` without calling
  `rt.frame` in between (see `a_landed_still_makes_poll_report_a_change`).
- Media cache rules (`tests/ui_media.rs`): a replaced file shows its new still; a missing file
  is never read; an unreadable file is read once; an evicted file is read again. Drive them
  through `Media::image` directly. Check each with the mutation it guards: drop the stamp
  check, keep `wanted` after a read, or drop `take_landed`.
- Decode retention: `Media::decodes()` counts fresh decodes, not cache hits. Scroll a 200-file
  library past the selected row and back and assert the count does not rise
  (`scrolling_away_and_back_reuses_the_selected_cells_decode`). The 128 MiB pixel budget is a
  unit test inside `src/ui/media.rs`, because it needs the private `cached_decode` to insert RGBA
  handles past `DECODE_BUDGET_BYTES`; wait for each decode (a pending one reports 0 bytes), then
  call `take_decodes_landed()` to end the commit — eviction only happens there, never on access.
- A visible screen over the budget must settle
  (`a_screen_needing_more_than_the_decode_budget_settles`): give `FakeSource` a `thumbnail` that
  returns `solid_bmp(url, 4096)`, a few-kilobyte RLE8 BMP that decodes to 64 MiB. Thumbnails
  decode at cell size, so run that runtime (and its `media.image` calls) at scale
  `4096.0 / grid::image_side(width, min_side)` or the BMP shrinks to the cell. The colour comes from the URL
  because Rune shares identical bytes as one decode. Two results exceed the budget; assert
  `decodes()` stays flat across further frames.
- Animation memory (`a_large_animation_animates_at_cell_size_without_holding_every_frame`):
  `tests/fixtures/large.gif` is 24 distinct 600×600 frames, so at scale 2 its frames at cell size
  cross `media::STREAM_ANIMATIONS_OVER`. A fixture whose frames fit under that threshold stays
  fully decoded and proves nothing; keep the frames distinct, as Rune may share identical ones.
  The other side is `a_small_animation_keeps_every_frame_decoded`: `animated.gif` (two 48×48
  frames) must report `decoded_bytes()` equal to two still frames (a `load_scaled` still is one
  frame's mip chain); streamed, it reports frame 0 plus its encoded bytes. Do not add a setup
  check against `STREAM_ANIMATIONS_OVER`: a mutated threshold then fails the setup, not the test.
- Loading text: a visible cell whose media has not arrived shows `Loading...` keyed
  `grid::loading_key(item)` (`loading-<cell key>`, never counted by the `cell-` filters). There is
  none for a missing file or a failed read/download, which keep the title fallback, and none for a
  cell outside `media::window(..)`. Test a no-loading case on a still cell: the selected cell always
  gets an animated handle, so `is_pending` has no effect there, and the caption also shows the
  title, so a title check alone passes with `Loading...` up. It is replaced
  by the `-image` element once the decode is ready; `app::poll` sees that through
  `Media::take_decodes_landed()` (`a_finished_decode_makes_poll_report_a_change`), so a test can
  wait on a handle and just advance frames. A still's own landing must repaint too
  (`a_still_cell_swaps_its_loading_text_for_the_image_once_decoded`): make the selected item one with
  no media, so no other landing re-runs the view.
- Layout numbers the user sees (8 px gutters, 4 px padding, 8 px radius, the back arrow's line)
  are asserted from rendered rects/`radius`/`inset` with literal values
  (`cells_are_8_apart_with_media_4_inside_an_8_rounded_box`), not only via the constants, so a
  changed constant fails against the spec. Padding covered by a `.border` is invisible to
  `rect`; check the selection ring (`grid::ring_key`) sits outside the box instead.
- `Image::is_animated()` is the check for a still: a `load_scaled` handle is not animated,
  a `Media::local_image` handle is.
- `tests/single_media_path.rs` is the structural guard: it scans `src/**/*.rs` and fails on
  `ImageCache::`, `.file(`, `.file_scaled`, `cache.load(`, `.load_scaled` or `on_scroll_offset`
  outside `src/ui/media.rs`.
  Verify it is live by planting `const X: &str = "cache.file(";` in `src/app.rs`, seeing the
  failure name the line, then removing it.

## Import screen tests (`tests/ui_import.rs`)

- Drive the real binding: `open_import(runtime)` then assert `Mode::Import`, no
  `grid` key, `import-grid`/`import-drop` present, `import-choose` **absent** (import is
  drag-and-drop only), and `footer-hints` still there.
- Drop files headlessly with `rt.drop_files(paths, Some((x, y)))` at
  `rt.find("import-drop")`; a `.txt` in the same drag is filtered by `accepts_extensions`, reaches
  `on_drop_rejected` instead, and is counted as skipped (`AppState::import_skipped_total`), never
  queued. Also call `state.add_import_files(&[txt])` directly to prove the queue's own extension
  guard (a portal can bypass the filter).
- The dropped files are the shared grid (`import-grid`), so decode counts follow the media-window
  tests: for 200 files assert `requested` grew by exactly the files in
  `media::window(grid_viewport_h, scroll_y, rows, media::row_height(grid_width, min_side))` rows (rows =
  `files.div_ceil(grid::columns(..))`), and that only the selected file is in `animated_paths()`.
  Find cells through `grid::cell_key(&state.import_items[n])`; the id is the full path, so two
  `cat.gif` from different folders get two cells.
- Import grid images wait like home ones: `media.local_image(path, grid::image_side(width, min_side),
  scale).wait()`, keep the handle alive across `rt.update(|_, tx| tx.instant()); rt.frame(..)`.
- Movement and `delete` on the import grid go through the configured bindings (`press`); assert
  `state.selected`, the queue's paths, and that the removed file still exists on disk. `poll`
  clamps the selection after a removal, so advance a frame first.
- The progress bar (`import-progress-row`) exists only while `import_running`. Each `poll` tick
  imports one file, so a click (two frames) already imports two: queue ten files to stay
  mid-batch, then `tx.instant()` before reading the fill's presented width.
- `tests/fixtures/pixel.png` is the committed PNG fixture (never generate one in a test).
- `rt.drop_files` bypasses the OS action negotiation, so it cannot catch a Wayland file-manager
  regression. `src/ui/import.rs` has a unit test on `drop_feedback()` (Copy preferred, Move
  advertised); re-check a real drag with `WAYLAND_DEBUG=1`: the target must send
  `set_actions(3, 1)` (copy|move, copy preferred) and the source must send `drop`; a copy-only
  target gets `set_actions(1,1)` and Hyprland drops the offer. Use a disposable copy of the
  dragged file and confirm it still exists afterwards.
- Frame bound test: compare `presented("import-grid")` bottom with `presented("footer")` top;
  the grid viewport uses `.grow(1.0).min_h(0.0)` so the grid (not the page) scrolls. Advance
  ~60 frames first so `presented` samples the settled import layout.

## Rename tests (`tests/ui_rename.rs`, library cases in `tests/manifest.rs`)

- Type the new name with one `Key::Text(..)`: the modal opens with the name selected, so the
  text replaces it. A blank name is `Key::Text("   ")`.
- Prove every outcome from disk: compare `Library::open(..)` rows `(id, kind, title, file)` in
  recency order before and after, with the other variant of the same id as the near miss.
- A rename refusal shows `RenameError::…to_string()` as `modal-message`; derive the expected text
  from the error, never a literal.
- A target that appears between the free-name check and the move is simulated with a dangling
  symlink: `exists()` reports it absent, `fs::rename` would replace it, `fs::hard_link` refuses it.
- The manifest-save rollback swaps `manifest.json` for a directory after the entry exists (as the
  `add_bytes` rollback test does), then asserts the old file is back and the new one absent.
- An import's id collision needs a free file name: rename the Klipy item `dog` to another title
  first so `dog.gif` is gone, then renaming an import to `dog` must still be refused.

## Delete tests (`tests/ui_delete.rs`)

- Build a temp library with both variants of one id (`cat.gif` + `cat.webp`), render home, and
  press the configured `Action::Delete`. First press: `state.delete_armed` is Some and the
  library directory listing (media files only) is unchanged.
- Danger border: read `ElementInfo.border_color` for `grid::box_key(selected item)` after
  ~20 frames and compare channels to `state.config.colors.danger` within `0.01`; the colour
  springs from accent, so exact equality fails.
- Second press: assert the armed kind's entry is gone (`library.find(..).is_none()`), its file
  is gone, the other variant survives, `Mode::Home` and the clamped index.
- Cancellation: any movement press clears `delete_armed` and restores `footer::hints`;
  advancing `DELETE_ARM_SECONDS * 60 + 5` frames expires it. Assert a following delete only
  arms again (entry count unchanged).
- Durations are pinned to the spec's 2 s / 1.5 s as literals: `press_timed` brackets the
  handler's clock, `advance_to` runs to 0.1 s before (still shown) and after (hints back).
- Refusal: seed `Mode::Search` with a `GifResult` without a file, press delete, and assert
  `state.status == Some(STATUS_DELETE_CACHED_ONLY)`; after
  `REFUSED_SECONDS * 60 + 5` frames the hints are back.
- Custom binding test: `state.config.keybinds.set(Action::Delete, vec![Combo::parse("x")…])`
  then press it; assert the footer contains `combo.render()` and not the default text.
- Failed delete: chmod the library directory `0o555` so `fs::remove_file` fails, press twice, and
  assert the footer starts with `STATUS_DELETE_FAILED`, the item is still in `visible_items()`,
  and the media listing plus `manifest.json` bytes are unchanged. Read the results, restore
  `0o755`, then assert. A file deleted behind the app's back still removes its entry, with no
  error status.

## Import pipeline tests (`tests/ui_import_pipeline.rs`)

- `library::import_file(library, runner, path, compress, added_at)` is the per-file unit; the
  app calls it from `poll`, one file per tick. Call `state.start_import()` (or click
  `import-start`) then one `frame` per expected file, asserting
  `state.import_progress == Some((n, total))` each time; the next tick finalises and clears it.
- `FakeRunner` writes canned bytes to `args.last()`: a `.gif` output is the compressed result,
  a `.webp` output the encoded picture. Big GIFs are the fixture bytes resized to
  `MAX_GIF_BYTES as usize + 1` (0xff padding keeps the GIF magic); a small GIF asserts zero
  magick calls and byte-identical storage.
- Same-name imports become `cat.gif`/`cat-1.gif` because `unique_import_id` runs before
  `add_bytes` (which would otherwise bump the existing id instead of adding a copy).
- mtime immutability: set it with `File::options().write(true)` +
  `set_times(FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(n)))`, and use
  whole seconds so the filesystem cannot round differently.
- A `.gif` holding text is the supported-extension undecodable case (sniff returns None);
  a failing fake magick covers the conversion-failure skip. Both count `import_skipped` and
  the batch continues.

## Library scan tests (`tests/library_scan.rs`, `tests/ui_home.rs`)

- `app::start(StartOptions { library: Some(opened_library), .. })` injects a temp library; for the
  real resolution path set `library_path` in a temp config and inject `HOME`/`XDG_STATE_HOME`.
  `start` runs the scan itself: pass `Library::open(dir)`, not a pre-scanned library.
- `Library::scan` drops vanished entries, removes other processes' temp files and returns the new
  files, oldest first. `app::start` adopts a file that needs no rewrite (WebP, GIF ≤
  `MAX_GIF_BYTES`) at once only when no older file is waiting for ImageMagick, so `state.items`
  holds it right after `start` only then. A big GIF or a PNG/JPEG waits in `state.optimise_queue`
  (holding back every newer file) for a background `library::prepare_file` run, which only starts
  once `app::setup` has given the app a waker: call `setup` (the `render` helper does) or the
  queue never moves.
- `a_file_unfinished_at_exit_is_picked_up_by_the_next_startup` drops the state before `setup`, so
  no pipeline thread ever starts: it proves an un-adopted file is left as it was and picked up
  next time, not a quit inside `magick`. The quit between a conversion's write and its rename is
  simulated by writing WebP bytes under a `.png` name
  (`a_conversion_interrupted_before_its_rename_is_finished_by_the_next_startup`).
- Every temp file is `library::temp_path` (`.gif-search-<pid>.<n>.<label>`); the scan removes
  only that shape, so a user's `.notes.<n>.<n>.tmp` survives. Stale temp names are built from `std::process::id().wrapping_add(1)` (another process) and
  `std::process::id()` (this one, which must survive); include unrelated dot files
  (`.directory`, a `.stfolder` directory, `.notes.tmp`) as near misses.
- The pipeline thread must call the waker, or an idle app never sees the result. Observe it by
  passing `app::setup` a waker that sets an `AtomicBool`, running one frame on an empty library (so
  no cell decode can wake it), then waiting on the flag in a bounded loop without frames
  (`the_background_optimisation_wakes_the_app_when_it_finishes`).
- Wait for it with a bounded `settle` loop that sleeps a few ms per frame; frames alone spin
  faster than the thread. `FakeRunner::gated()` blocks inside `magick` until the test sends on
  the returned channel (or drops it), which keeps a file mid-optimisation while the test checks the
  footer count, frame latency, and user actions; a frame that waited for it fails the elapsed check.
- "Replaced only after fully written": call `prepare_file` first, then chmod the library directory
  `0o555` and call `Library::adopt`. The file itself stays writable, so only an in-place write would
  succeed; assert the error, the original bytes, no temp file, and the manifest bytes unchanged.
  Chmod before `prepare_file` fails inside the pipeline instead and proves nothing.
- The scan uses file mtimes, not the frame clock. Force ordering/ties with
  `File::set_times(FileTimes::new().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(n)))`.
- `std::thread::sleep` between writes is flaky for ordering; set mtimes explicitly instead.
- A tie-break test needs many ties (ten) created out of name order: with two or three, creation or
  directory order can match the expected order by chance and the test passes without the tie-break.
- Home item ids are file stems; variants of one id get keys `cell-<id>-<ext>` via
  `grid::cell_key`, so count cells with `key.starts_with("cell-") && !key.ends_with("-image")`.
- An empty home still renders `search`, `grid`, and `footer-hints`; focus comes from `poll`, so
  check `presented_focus_key()` after a frame.
- Scroll preservation (T1): scroll with `tx.scroll_to_instant("grid", 0.0, offset)` and assert
  `state.scroll_y`. Rune clamps the offset itself when a filter shrinks the content, but only a
  frame or two after the new layout — advance a few frames before asserting. New search and going
  home reset to 0; Escape to the grid and delete keep the offset. Assert a reset after exactly one
  frame: focusing the first cell scrolls the grid back a frame later even without the reset.
- Off-screen animation (T4): the visible animated cell sets `runtime.animating`; after scrolling the
  animated cell out and settling, `animating` must be false and `stats.commits` must not grow over
  idle frames (`scrolled_away_animations_stop_and_idle_frames_do_not_commit`). Rune culls
  off-screen elements, so this measures the framework and the media window together; the decode
  request guard is the separate `requested()` test.

## Image tests (`tests/ui_images.rs`)

- Fixtures are tiny real GIF/WebP files under `tests/fixtures/`; never generate them in a test
  and never call `magick`.
- Decode through `state.media.local_image(path, grid::image_side(width, min_side), scale)` so the test shares the view's
  content-keyed decode, keep the handles alive across `rt.update(|_, tx| tx.instant());
  rt.frame(..)`, then drop them. Dropping before the commit frees the decode and the view shows
  the fallback. `tx.instant()` matters: `presented()` otherwise returns an in-between spring
  rect after the pending placeholder changes size.
- The decode size follows the window: the view passes `grid::image_side(state.grid_width, state.config.grid_min_side)`, so a
  test's handle shares the view's decode only at the same width (the default `grid_width` equals
  `app::WINDOW_SIZE.0`; the shared `image_side()` is that size). Prove a view
  decode with `Media::decodes()` staying flat across the test's own request.
- For square grid geometry, use `common::assert_square_size` to allow for Rune’s subpixel rounding.
- Assert the painted `presented("cell-…-image")` rect against `grid::image_side(..)`: the cell always
  paints the full box with `SurfaceFit::Fit`, before and after decode, so a pending image and the
  decoded one occupy the same rect. The source aspect ratio is preserved by the framework inside
  that box, not by the element rect; `ElementInfo` exposes no fit mode, so a source scan guards
  `Fit` versus `Fill`.
- Missing/undecodable files are behaviour: no image element, the title text remains, no panic.

## Real process runner (`tests/command.rs`)

- `SystemRunner` captures stderr in a temp **file**, not a pipe: `wl-copy` forks and keeps
  inherited pipe descriptors open, so `wait_with_output` used to hang until the daemon exited.
  `wait_with_timeout` returns the `ExitStatus`, then the runner reads/removes the stderr file.
- Unix regression tests use `sh -c`: one exits 3 with stderr (`echo boom >&2`), one starts
  `sleep 2 &`; assert the runner returns in under a second. Apart from the `default_path` child
  run above, this is the only test that spawns a process, and it never runs a clipboard tool or
  `magick`.

## Copy UI tests (`tests/ui_copy.rs`)

- A test state in `Mode::Search` must carry a non-empty `query`/`search_query`, or the first
  `poll` treats it as the empty-query home transition and clears `items`; `request_copy` then
  silently finds nothing.
- Focus a cell (or leave focus unfocused and rely on `Runtime::on_key`); do not focus the `grid`
  viewport for Enter tests. Clicking a cell in the headless runtime can report `None`, which also
  exercises the unfocused app handler.
- The status paints on the key frame (`copy_cooldown`), the copy runs on the next frame. Assert
  `STATUS_COPYING_GIF` before the second `frame`, then the success/failure constant.
- Derive copy/copy-once key events from `keybinds.get(Action::Copy/CopyOnce)` with the shared
  `key_event(combo)` helper; never hard-code `Enter`/`Ctrl+Enter`.
- Use `FakeClipboard` (`calls`, `failing`), a recording `CommandRunner`, and a temp library +
  temp copy-once dir. Success sets `quit_requested`; failure keeps it false and the selection.

## First-frame WebP tests (`tests/ui_copy_image.rs`)

- The magick args are `<input>[0] -quality WEBP_QUALITY <output>.webp`; assert the selector,
  `WEBP_QUALITY`, and that no `-resize` appears. The output temp path must keep a `.webp`
  extension or ImageMagick cannot infer the encoder — `temp_path(dir, "first-frame.webp")`.
- The fake runner writes a real fixture WebP; then assert the copied file equals it and the
  manifest holds both `cell-<id>-gif` and `cell-<id>-webp` entries.
- `STATUS_IMAGE_FAILED` prefixes an encode failure exactly once (`Could not create image: …`,
  from `SaveError::Imaging`); a clipboard failure shows the clipboard error alone. Assert the
  whole footer with `assert_eq!`. A failed encode leaves no manifest entry, no clipboard call, and
  no temp file.
- Cached WebP: seed the library with `Kind::Webp`, then `copy_image` must make zero
  `GifSource::download` calls and zero magick calls.

## Clipboard and runner tests (`tests/clipboard.rs`)

- `command::CommandRunner` is the only process boundary. A fake records `(program, argv, stdin)`
  and returns queued `CommandError`s; no test runs `wl-copy`, `xclip`, `xsel`, `osascript`,
  `magick`, or the real Windows clipboard.
- Windows file-drop goes through `SystemClipboard::with_windows_copy` (`WindowsCopy`); the
  `#[cfg(not(windows))]` test proves the no-backend `Missing`, the injected tests prove the
  call and the `Failed` mapping. The two-line `arboard` call itself is manual, like the Mac
  Spotlight/paste checks.
- Assert the exact argv and stdin bytes. Build the expected URI with `library::file_url(&path)`,
  not a copied literal, and check a hostile filename (`#?&;$ "'` and a newline) still yields one
  trailing newline and the fixed argv.
- X11 falls back from `xclip` to `xsel` only on `CommandError::NotFound`; queue two responses in
  the fake and assert both calls.
- `catch_unwind` over a clipboard that holds `Arc<dyn CommandRunner + Send + Sync>` needs
  `std::panic::AssertUnwindSafe`.
- The app's runner (`AppState.runner`, `StartOptions.runner`, `SystemClipboard`) is
  `Arc<dyn CommandRunner + Send + Sync>`, because the startup optimisation runs it on a background
  thread. A fake injected there records through `Mutex`/atomics, not `RefCell`/`Cell`. Functions
  that take `&dyn CommandRunner` (`library::save`, `prepare_file`) still accept a `RefCell` fake.

## GIF save tests (`tests/library_save.rs`)

- `GifSource` has a default `download` that errors; fakes override it and record URLs. Existing
  search-only fakes compile unchanged.
- `save(kind, library, &dyn GifSource, result, &dyn CommandRunner, added_at)` takes trait objects,
  so tests pass `runner.as_ref()` from an `Arc<TestRunner>` they also inspect.
- Build the expected magick argv from `COMPRESS_FUZZ`, `COMPRESS_MAX_WIDTH` and `COMPRESS_COLORS`.
  The fake writes its canned bytes to the last argv path; for larger/empty/timeout cases it
  returns or writes the wrong thing and the test asserts the original bytes survive.
- Threshold tests use `MAX_GIF_BYTES` exactly and +1; never write `500 * 1024` there. The spec
  numbers themselves (500 KiB, both passes' width/colours/fuzz, 1.5 MiB) are pinned as literals
  in their own tests only. `TestRunner.timeouts` records each call's timeout: every pass gets the
  full `MAGICK_TIMEOUT`.
- The second pass: `TestRunner::sequence` gives one action per magick call (the last repeats).
  `save_big(first, second)` starts from an original over `STRONG_COMPRESS_ABOVE_BYTES`
  (`BIG_ORIGINAL`) and returns the stored bytes, the calls and the stored `compression_failed`;
  `save_with_two_passes` is its case where the first pass writes exactly that size (no second
  call) or +1 (second call, from the same input path). A first pass that does not beat the
  original (`failed_first_passes()`: larger, equal, empty, error, timeout) still runs the second.
- `compression_failed` is set only when compression ran and no pass beat the original. Read it
  back from disk (`failed_flag` reopens the library); an original under the strong threshold
  makes one call, so a single failing action covers it. The grid colour check is
  `a_gif_that_could_not_be_compressed_shows_its_size_in_accent` (`tests/ui_home.rs`): a flagged
  and an unflagged entry, `size-<cell key>` `text_color` against `config.colors`.
- After every failure path, walk the library directory and assert no dotfile/`*.tmp` remains;
  the compression input/output temps live inside the library so "same directory rename" holds.

## Startup tests (`tests/startup.rs`)

- Inject logical display height through `StartOptions::display_height`; use `None` to exercise the
  fallback without reading the host display.

- `app::start(StartOptions { config_path, env, requirements, command, source })` is pure and
  fully injected: a temp config path, an env closure, a fake `requirements::Env`, and an
  `Rc<FakeSource>` whose `RefCell<Vec<…>>` records every call.
- Assert both state (`mode`, `modal`, `config.api_key`) and the rendered tree
  (`Runtime` + `app::view`), e.g. `find("search").is_none()` while a modal blocks home.
- Submit the API-key modal through the real UI in tests: type with
  `rt.key(KeyEvent { key: Key::Text("new-key".into()), .. })`, press Enter, advance frames.
  Then assert the file on disk and that the fake source saw no requests.
- Manual headless runs must not touch the real config:
  `HOME=/tmp/opencode/gif-home target/debug/gif-search --snap … --scene home`.
  (Startup writes `$HOME/.config/gif-search/config.toml` and creates the directory.)

## Klipy tests (`tests/klipy.rs`, `tests/fixtures/`)

- Fixtures are real-shaped JSON: `{ "data": { "has_next": bool, "data": [ … ] } }`, each item
  `{ id, title, type, file: { sm|md|hd: { gif: { url, width, height } } } }`.
- Parsing is a pure free function `parse_search_response(&str) -> Result<Page, KlipyError>`,
  tested with `include_str!("fixtures/…json")`; add fixtures rather than inline blobs when the
  shape matters.
- The transport side is tested without network through pure helpers:
  `HttpSource::new(key).request_url(q, page, per_page)` and `HttpSource::user_agent()`.
  Never call `HttpSource::search` in a test.
- Error assertions check the rendered `to_string()` contains no API key; `KlipyError::http`
  deliberately carries only the status code, never the URL.
- Fake sources (startup/search UI tests) implement `GifSource` with a
  `RefCell<Vec<(query, page, per_page)>>` recorder.

- Focus for key tests: click the element (`rt.pointer_down/up` at `rt.find(key)`) then
  advance frames; `rt.presented_focus_key()` confirms. Seed `rt.on_key`/`rt.poll` before
  the first frame when testing app-level keys and upkeep.
- The footer status text lives in `footer-hints`. Read it before and after
  advancing enough frames to pass `status_until`.

## Search UI tests (`tests/ui_search.rs`)

- `FakeSource` holds `RefCell<VecDeque<Result<Page, KlipyError>>>` so each request pops the
  next canned response and the recorded `(query, page, per_page)` calls stay inspectable.
- Typing arms a debounce (`debounce_ms`, default 1000): no status and no request while the
  wait runs; `Searching` shows once the request fires, then the page lands. Step frames until
  the status appears (loading frame) and until the fake records the call (landed page); a
  `wait_for_calls`-style bounded helper returns the moment the request runs, before a
  follow-up page can fire, so pagination tests can catch the queued state.
- Focus handoff is asserted with `rt.presented_focus_key()`: the box keeps focus while
  loading, then page 1 hands focus to the grid on success and on failure (the failure keeps
  the query and the library hits). Enter in the box only defocuses to the grid and never
  searches; a pending debounce still fires on its timer. The initial focus comes from the
  app's `poll`, not from an explicit click.
- Pagination tests loop a bounded number of frames, then assert the exact call list; do not
  poll forever.
- `Loading more gifs…` is visible on the frame where `state.request` holds page 2 and the source
  has seen one call; step frames until then. `request` is a single slot, so removing its
  `request.is_some()` guard in `request_next_page` is an equivalent mutant today; the
  repeated-visibility test guards against a future request queue.

## Scripted end-to-end pass (`--script`)

The debug binary can drive the real app headlessly with `--script file.json --frames N`, which
is how a manual pass is repeatable:

```json
[
  {"t": 0.2, "type": "key", "name": "i", "ctrl": true},
  {"t": 0.5, "drop_files": {"paths": ["/a.gif", "/b.png"], "key": "import-drop", "hover": 0.2}},
  {"t": 1.6, "type": "click", "key": "import-start"},
  {"t": 2.0, "type": "key", "name": "d", "ctrl": true},
  {"t": 2.5, "type": "key", "name": "d", "ctrl": true}
]
```

- Named keys are the key's `dom_name`/`script_name`: `"Escape"` works, `"esc"`/`"escape"` do
  **not** (`unknown key`), while `"Enter"`, `"Left"` etc. match their DOM names.
- `drop_files` takes `path`s plus a target `key` (element centre) and drops after `hover`
  seconds.
- A throwaway `HOME` starts with no API key, so the key modal blocks the home/import screens and
  `drop_files` fails with `no element with key "import-drop"`. Pre-write
  `$HOME/.config/gif-search/config.toml` with `api_key = "test-key"` (plus any `library_path`)
  before the scripted run; import/delete never touch the network, so a fake key is enough.
- Use a throwaway `HOME`; startup writes the config and library under it. Inspect
  `$HOME/.local/state/gif-search/manifest.json` plus the directory listing, and compare
  `sha256sum` of the originals before/after to prove they were only read.
- A `library_path` claim is checkable the same way: pre-write the config with
  `library_path = "/tmp/…/sync"`, run `--scene home --snap`, and confirm `manifest.json` appears
  in that directory while the default one is never created.
- This is also the way to see the real ImageMagick path (a padded 600×600 plasma GIF over
  `500 KiB` for compression; `pixel.png`/`pixel.jpg` for first-frame WebP). The test suite
  still never runs `magick`.

Test the Import file picker with `Runtime::resolve_file_dialog_files` after pressing Browse.
Test the Settings folder picker with `Runtime::resolve_file_dialog` after pressing Browse.
Assert the config-folder button's queued request with `Runtime::take_path_requests`.
Advance a frame to deliver the answer before pressing Save. Use a temporary config and folder.

## Packaging checks

- Verify install without touching the real home:
  `HOME=/tmp/opencode/install-home just install`, run `…/.local/bin/gif --version`, inspect
  the generated `.desktop`, then run `just uninstall` twice (must stay silent and succeed).
- On macOS, `just install` also writes `~/Applications/gif-search.app` with
  `Contents/MacOS/gif` and a `Contents/Info.plist` generated by `gif_search::bundle` (its keys,
  bundle id, executable and crate version are unit-tested on every OS); `just uninstall` removes
  the bundle. The Spotlight launch, animated paste and `prewarm_gpu` call are manual Mac checks.
- On Windows, point `LOCALAPPDATA` at a temporary directory to check install and uninstall. Run
  the installed executable with `--version` before uninstalling.
- Final gate: `just lint` and `just test`. On Unix also run `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline`.

## Environment rules

- No test may hit the network. Klipy is tested against fixtures and a `FakeSource`; the
  HTTP client is never constructed in tests.
- No test needs a display server: UI tests use `Runtime`, never `rune::run`.
- No test reads or writes the developer's real `~/.config`, `~/.local/share` or temp
  library. Paths are injected (`Config::load(path)`, `Env` structs); temporary
  directories come from `tempfile`.
- Time, env vars, and `PATH` lookups are injected, not read from the process, when the
  behaviour under test depends on them.

## TDD

Write the failing test first and run it to confirm the failure reason. Implement, then
`just lint && just test` must pass before the commit. Headless UI checks also include
running the debug binary with `--snap`, `--tree`, and `--list-scenes` (see the `rune`
skill).

## Single-source linter (`tests/no_duplicated_defaults.rs`)

This test scans every `tests/**/*.rs` file, `tests/common/` included, for literals copied from production
defaults, and builds the forbidden strings from `DEFAULT_PER_PAGE`, `DEFAULT_GRID_MIN_SIDE`, `palette::DEFAULTS`,
`keybinds::DEFAULTS`, `footer::hints(&Keybinds::default(), footer::Screen::Home)`, and `app::WINDOW_SIZE`:

- seeded TOML lines (`per_page = …`, `grid_min_side = …`, role hexes, binding lines),
- rendered footer hints (`Enter Copy`, `H/J/K/L Move`, …),
- the window-size pair (`1056.0, 720.0`).

It skips itself. To verify it is live, append a real default line to any test (e.g.
`// move_left = ["h", "left"]`), run `cargo test --test no_duplicated_defaults`, confirm
it names the file, then remove it. If a legitimate test needs the literal text of
a default, that test is wrong — derive it or move the check into production.

## Colour linter

`tests/no_hardcoded_colors.rs` is a test, not a separate tool: `just lint` runs it by
name, and `just test` runs it with everything else. It walks `src/**/*.rs` itself, so
it has no external dependencies.

- `tests/theme.rs` also proves config roles reach each screen headlessly: build a sentinel
  `Palette` (seven distinct hexes), assign `state.config.colors`, render `app::view`, and assert
  `ElementInfo.fill` / `text_color` / `border_color` on home, search, import and modal. The armed
  home cell's danger border springs from accent, so advance ~30 frames before comparing. The
  import checkbox box is keyed `import-compress-box` for its accent fill; the modal link text and
  primary label are found by their `text` (their elements carry no key).

- Exemption is the exact relative path `src/theme/palette.rs`; there are no globs or
  per-line ignores.
- It masks `//` and nested `/* */` comments (preserving columns and line numbers) before
  scanning, so a comment that mentions a colour is not paint.
- It flags `#` + 3/6 hex digits and the constructor spellings `rgb(`, `rgba(`, `hsl(`,
  `hsla(`, `Color::hex`, `Color::rgb` (which also covers `Color::rgba`), `Color::hsl` (covers
  `Color::hsla`), and `color::*`. A bare `rgb(`/`rgba(`/`hsl(`/`hsla(` preceded by `.` or `::`
  is a pixel or surface API (`ImageCache::rgba`, `cache.rgba`), not paint, and is skipped; keep
  the `Color::`/`color::` entries for the colour spellings.
- `El::fill` takes a `Color`, not a string, so a fake `.fill("#ff0000")` will not compile;
  to verify the linter manually, insert `let _leak = "#ff0000";` into `src/app.rs`, run
  `cargo test --test no_hardcoded_colors`, then remove it.

Use a fake transport that supplies an owned `GifSource::background` to exercise the network
workers and drive frames until their results land.
