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

## Commands

- `just test` — `cargo test` (unit + integration). This is the gate.
- `just lint` — `cargo fmt --check`, `cargo clippy -- -D warnings`, then the colour
  linter test. Lint must pass before every commit; the pre-commit hook runs it.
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

## Packaging checks

- Verify install without touching the real home:
  `HOME=/tmp/opencode/install-home just install`, run `…/.local/bin/gif --version`, inspect
  the generated `.desktop`, then run `just uninstall` twice (must stay silent and succeed).
- Final gate: `env -u DISPLAY -u WAYLAND_DISPLAY cargo test --offline` plus `just lint`.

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
`just test` and `just lint` must pass before the commit. Headless UI checks also include
running the debug binary with `--snap`, `--tree`, and `--list-scenes` (see the `rune`
skill).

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
