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

Read `mutants.out/missed.txt`.

- Every missed mutant is a gap to close, or an equivalent mutant (no observable change)
  with a one-line reason.
- It replaces whole function bodies and swaps operators. It never deletes single
  statements, so cleanup, rollback and `save` calls inside a function still need a hand
  check: delete the line and run the test.
- `/review-commit <sha>` runs the full review: mutants, a test and spec review, and a
  targeted code pass.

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


| Kind | Where |
| --- | --- |
| Pure logic, parser details | `#[cfg(test)]` module beside the code in `src/` |
| Behaviour across modules / CLI / config files | `tests/*.rs` integration tests |
| UI behaviour | `tests/ui_*.rs` using Rune's headless `Runtime` |
| JSON/TOML fixtures | `tests/fixtures/` (committed, small) |

One integration test file per area, named after the area (`tests/config.rs`,
`tests/keybinds.rs`, `tests/klipy.rs`, `tests/ui_search.rs`, …), matching the test
inventory in `docs/phase-1-todo.md`.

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

## Keybinding tests (`tests/keybinds.rs`)

- Build key events directly: `KeyEvent { key: Key::Text("d".into()), mods: Mods { ctrl: true, ..Default::default() } }`.
- Never repeat the defaults. `Keybinds::default()` is the source: walk `Action::ALL`, assert
  every action has a combo, and assert each combo `matches` the event built from that combo
  (a local `event_for(&Combo)` helper). That proves the app recognises its real defaults.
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
- Use `app::WINDOW_SIZE` for the `Runtime` viewport and bounds; never repeat `(1040.0, 720.0)`.
- Footer-hint checks derive the expected text from the configured `Keybinds` (for example
  `combo.render()`), never from the default key names.

## Library path tests (`tests/library_paths.rs`)

- `Config::library_path` stays `Option<String>`; `library::paths::resolve(configured, env)` does the
  expansion/validation. Tests inject `HOME`/`XDG_STATE_HOME` through the same closure style as the
  config tests and a `tempfile::tempdir()` home; never read the process environment.
- `XDG_STATE_HOME` wins over `HOME/.local/state`; the default directory name comes from
  `library::paths::DEFAULT_NAME`, not a literal.
- Unwritable-directory tests chmod to `0o555` and restore `0o755` before the tempdir drops.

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
  `GifSource::download` for it, and the next commit paints `cache.load(bytes)`. A failure is
  remembered and shows the title fallback; it must not set a footer status.
- `tests/ui_media.rs` asserts laziness: after a 50-result page lands, no download happened in
  that frame; the visible window's URLs download on the following ticks (one per frame); an
  off-screen URL never appears in the recorder. Seed the media object with
  `app::setup(&mut state, Arc::new(|| {}))` in every search runtime helper, or no thumbnail
  code runs at all.
- Media window tests build a 200-file temp library and read the answer from
  `state.media.requested()` (a sorted set of `file:<path>` / `remote:<url>` keys). Compute the
  expected rows with `media::window(state.grid_viewport_h, state.scroll_y, rows)` and sort the
  expected paths — the manifest orders a freshly copied library by mtime, so filename order is
  not the grid order.
- Scroll deterministically with `rt.update(|_, tx| tx.scroll_to_instant("grid", 0.0,
  media::row_height()))`, then a few frames; assert `state.scroll_y` moved, the first row's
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
- `Image::is_animated()` is the check for a still: a `load_scaled` handle is not animated, a
  `file` handle is.
- `tests/single_media_path.rs` is the structural guard: it scans `src/**/*.rs` and fails on
  `ImageCache::`, `.file(`, `cache.load(` or `on_scroll_offset` outside `src/ui/media.rs`.
  Verify it is live by planting `const X: &str = "cache.file(";` in `src/app.rs`, seeing the
  failure name the line, then removing it.

## Import screen tests (`tests/ui_import.rs`)

- Drive the real binding: `press(runtime, Action::Import)` then assert `Mode::Import`, no
  `grid` key, `import-drop`/`import-choose`/`import-start` present, `footer-hints` still there.
- Drop files headlessly with `rt.drop_files(paths, Some((x, y)))` at
  `rt.find("import-drop")`; a `.txt` in the same drag is filtered by `accepts_extensions` and
  never reaches the queue. Also call `state.add_import_files(&[txt])` directly to prove the
  queue's own extension guard (a portal can bypass the filter).
- The picker test: click `import-choose`, advance, assert `rt.file_dialog().is_some()`, then
  `rt.resolve_file_dialog(Some(path))` and advance. Do it twice with different files to prove
  accumulation.
- Preview decode counts come from the same `state.media.requested()` set as the media-window
  tests. For 200 dropped files assert `requested` grew by exactly
  `media::window(import_viewport_h, import_scroll_y, files.len(), import::PREVIEW_HEIGHT)`
  rows, and that `preview-<n>-image` is absent after scrolling past it. `import::PREVIEW_HEIGHT`
  is the row height (one file per row), unlike the grid's cell row.
- Preview images wait like grid images: `media.local_image(path, scale).wait()`, keep the
  handles alive across `rt.update(|_, tx| tx.instant()); rt.frame(..)`, then drop.
- `tests/fixtures/pixel.png` is the committed PNG preview fixture (never generate one in a
  test).
- `rt.drop_files` bypasses the OS action negotiation, so it cannot catch a Wayland file-manager
  regression. `src/ui/import.rs` has a unit test on `drop_feedback()` (Copy preferred, Move
  advertised); re-check a real drag with `WAYLAND_DEBUG=1`: the target must send
  `set_actions(3, 1)` (copy|move, copy preferred) and the source must send `drop`; a copy-only
  target gets `set_actions(1,1)` and Hyprland drops the offer. Use a disposable copy of the
  dragged file and confirm it still exists afterwards.
- Frame bound test: compare `presented("import-list")` bottom with `presented("footer")` top;
  the import screen uses `.grow(1.0).min_h(0.0)` so the list (not the page) scrolls.

## Delete tests (`tests/ui_delete.rs`)

- Build a temp library with both variants of one id (`cat.gif` + `cat.webp`), render home, and
  press the configured `Action::Delete`. First press: `state.delete_armed` is Some and the
  library directory listing (media files only) is unchanged.
- Danger border: read `ElementInfo.border_color` for `grid::cell_key(selected item)` after
  ~20 frames and compare channels to `state.config.colors.danger` within `0.01`; the colour
  springs from accent, so exact equality fails.
- Second press: assert the armed kind's entry is gone (`library.find(..).is_none()`), its file
  is gone, the other variant survives, `Mode::Home` and the clamped index.
- Cancellation: any movement press clears `delete_armed` and restores `footer::hints`;
  advancing `DELETE_ARM_SECONDS * 60 + 5` frames expires it. Assert a following delete only
  arms again (entry count unchanged).
- Refusal: seed `Mode::Search` with a `GifResult` without a file, press delete, and assert
  `state.status == Some(STATUS_DELETE_CACHED_ONLY)`; after
  `DELETE_REFUSED_SECONDS * 60 + 5` frames the hints are back.
- Custom binding test: `state.config.keybinds.set(Action::Delete, vec![Combo::parse("x")…])`
  then press it; assert the footer contains `combo.render()` and not the default text.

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
- The scan uses file mtimes, not the frame clock. Force ordering/ties with
  `File::set_times(FileTimes::new().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(n)))`.
- `std::thread::sleep` between writes is flaky for ordering; set mtimes explicitly instead.
- Home item ids are file stems; variants of one id get keys `cell-<id>-<ext>` via
  `grid::cell_key`, so count cells with `key.starts_with("cell-") && !key.ends_with("-image")`.
- An empty home still renders `search`, `grid`, and `footer-hints`; focus comes from `poll`, so
  check `presented_focus_key()` after a frame.

## Image tests (`tests/ui_images.rs`)

- Fixtures are tiny real GIF/WebP files under `tests/fixtures/`; never generate them in a test
  and never call `magick`.
- Decode through `state.media.local_image(path, scale)` so the test shares the view's
  content-keyed decode, keep the handles alive across `rt.update(|_, tx| tx.instant());
  rt.frame(..)`, then drop them. Dropping before the commit frees the decode and the view shows
  the fallback. `tx.instant()` matters: `presented()` otherwise returns an in-between spring
  rect after the pending placeholder changes size.
- Assert the painted `presented("cell-…-image")` rect against `grid::CELL_*`; derive the expected
  aspect ratio from the decoded `[w, h]`, not from fixture literals.
- Missing/undecodable files are behaviour: no image element, the title text remains, no panic.

## Real process runner (`tests/command.rs`)

- `SystemRunner` captures stderr in a temp **file**, not a pipe: `wl-copy` forks and keeps
  inherited pipe descriptors open, so `wait_with_output` used to hang until the daemon exited.
  `wait_with_timeout` returns the `ExitStatus`, then the runner reads/removes the stderr file.
- Unix regression tests use `sh -c`: one exits 3 with stderr (`echo boom >&2`), one starts
  `sleep 2 &`; assert the runner returns in under a second. This is the only test that spawns a
  real process and it never runs a clipboard tool or `magick`.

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
- `STATUS_IMAGE_FAILED` is the prefix of the failure footer (`Could not create image: …`); a
  failed encode leaves no manifest entry, no clipboard call, and no temp file.
- Cached WebP: seed the library with `Kind::Webp`, then `copy_image` must make zero
  `GifSource::download` calls and zero magick calls.

## Clipboard and runner tests (`tests/clipboard.rs`)

- `command::CommandRunner` is the only process boundary. A fake records `(program, argv, stdin)`
  and returns queued `CommandError`s; no test runs `wl-copy`, `xclip`, `xsel`, `osascript` or
  `magick`.
- Assert the exact argv and stdin bytes. Build the expected URI with `library::file_url(&path)`,
  not a copied literal, and check a hostile filename (`#?&;$ "'` and a newline) still yields one
  trailing newline and the fixed argv.
- X11 falls back from `xclip` to `xsel` only on `CommandError::NotFound`; queue two responses in
  the fake and assert both calls.
- `catch_unwind` over a clipboard that holds `Rc<dyn CommandRunner>` needs
  `std::panic::AssertUnwindSafe`.

## GIF save tests (`tests/library_save.rs`)

- `GifSource` has a default `download` that errors; fakes override it and record URLs. Existing
  search-only fakes compile unchanged.
- `save_gif(library, &dyn GifSource, result, &dyn CommandRunner, added_at)` takes trait objects,
  so tests pass `runner.as_ref()` from an `Rc<TestRunner>` they also inspect.
- Build the expected magick argv from `COMPRESS_FUZZ`, `COMPRESS_MAX_WIDTH` and `COMPRESS_COLORS`.
  The fake writes its canned bytes to the last argv path; for larger/empty/timeout cases it
  returns or writes the wrong thing and the test asserts the original bytes survive.
- Threshold tests use `MAX_GIF_BYTES` exactly and +1; never write `500 * 1024`.
- After every failure path, walk the library directory and assert no dotfile/`*.tmp` remains;
  the compression input/output temps live inside the library so "same directory rename" holds.

## Startup tests (`tests/startup.rs`)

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
- The footer is a single `footer-hints` text element; status tests read it before and after
  advancing enough frames to pass `status_until`.

## Search UI tests (`tests/ui_search.rs`)

- `FakeSource` holds `RefCell<VecDeque<Result<Page, KlipyError>>>` so each request pops the
  next canned response and the recorded `(query, page, per_page)` calls stay inspectable.
- The loading frame and the result frame are separate: one `frame` after Enter shows
  `Searching “…”` with zero calls, the next runs the queued request.
- Focus handoff is asserted with `rt.presented_focus_key()` (`"grid"` after success,
  `"search"` after failure). The initial focus comes from the app's `poll`, not from an
  explicit click.
- Pagination tests loop a bounded number of frames, then assert the exact call list; do not
  poll forever.

## Scripted end-to-end pass (`--script`)

The debug binary can drive the real app headlessly with `--script file.json --frames N`, which
is how a manual pass is repeatable:

```json
[
  {"t": 0.2, "type": "key", "name": "i", "ctrl": true},
  {"t": 0.5, "drop_files": {"paths": ["/a.gif", "/b.png"], "key": "import-drop", "hover": 0.2}},
  {"t": 0.9, "type": "click", "key": "import-choose"},
  {"t": 1.3, "type": "file-dialog", "path": "/c.gif"},
  {"t": 1.6, "type": "click", "key": "import-start"},
  {"t": 2.0, "type": "key", "name": "d", "ctrl": true},
  {"t": 2.5, "type": "key", "name": "d", "ctrl": true}
]
```

- Named keys are the key's `dom_name`/`script_name`: `"Escape"` works, `"esc"`/`"escape"` do
  **not** (`unknown key`), while `"Enter"`, `"Left"` etc. match their DOM names.
- `drop_files` takes `path`s plus a target `key` (element centre) and drops after `hover`
  seconds; `file-dialog` answers the open dialog the same way a test calls
  `rt.resolve_file_dialog`.
- Use a throwaway `HOME`; startup writes the config and library under it. Inspect
  `$HOME/.local/state/gif-search/manifest.json` plus the directory listing, and compare
  `sha256sum` of the originals before/after to prove they were only read.
- This is also the way to see the real ImageMagick path (a padded 600×600 plasma GIF over
  `500 KiB` for compression; `pixel.png`/`pixel.jpg` for first-frame WebP). The test suite
  still never runs `magick`.

## Packaging checks

- Verify install without touching the real home:
  `HOME=/tmp/opencode/install-home just install`, run `…/.local/bin/gif --version`, inspect
  the generated `.desktop`, then run `just uninstall` twice (must stay silent and succeed).
- Final gate: `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline` plus `just lint && just test`.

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

This test scans every top-level `tests/*.rs` file for literals copied from production
defaults, and builds the forbidden strings from `DEFAULT_PER_PAGE`, `palette::DEFAULTS`,
`keybinds::DEFAULTS`, `footer::hints(&Keybinds::default())`, and `app::WINDOW_SIZE`:

- seeded TOML lines (`per_page = …`, role hexes, binding lines),
- rendered footer hints (`Enter Copy`, `H/J/K/L Move`, …),
- the window-size pair (`1040.0, 720.0`).

It skips itself. To verify it is live, append a real default line to any test (e.g.
`// move_left = ["h", "left"]`), run `cargo test --test no_duplicated_defaults`, confirm
it names the file and line, then remove it. If a legitimate test needs the literal text of
a default, that test is wrong — derive it or move the check into production.

## Colour linter

`tests/no_hardcoded_colors.rs` is a test, not a separate tool: `just lint` runs it by
name, and `just test` runs it with everything else. It walks `src/**/*.rs` itself, so
it has no external dependencies.

- Exemption is the exact relative path `src/theme/palette.rs`; there are no globs or
  per-line ignores.
- It masks `//` and nested `/* */` comments (preserving columns and line numbers) before
  scanning, so a comment that mentions a colour is not paint.
- It flags `#` + 3/6 hex digits and the constructor spellings `rgb(`, `rgba(`, `hsl(`,
  `hsla(`, `Color::hex`, `Color::rgb`, `color::hex(`.
- `El::fill` takes a `Color`, not a string, so a fake `.fill("#ff0000")` will not compile;
  to verify the linter manually, insert `let _leak = "#ff0000";` into `src/app.rs`, run
  `cargo test --test no_hardcoded_colors`, then remove it.
