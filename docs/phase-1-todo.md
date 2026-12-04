# Phase 1 — work order

**Status: complete.** Implemented and squash-merged into `feat/rust-rewrite` (`f21ecf1`).
Kept as the reference for how phase work is written; new work goes in
[`docs/phase-2-todo.md`](phase-2-todo.md).

Read [`docs/spec.md`](spec.md) first; it is the product truth. This file is the phase-1
execution plan: what to build, in what order, and the tests that must exist before each
piece of code. `spec.md` wins on behaviour; this file wins on sequencing.

Phase 1 is a vertical slice with no library writes and no copy pipeline. It ends with an
app that: starts, seeds and validates its config, checks its requirements, asks for an API
key, shows an (empty) library grid with live filtering, searches Klipy, and paginates.

## Ground rules

- **TDD is mandatory.** For every task: write the failing test, run it, watch it fail for
  the expected reason, implement, run `just test` and `just lint`, then commit.
- One task per commit. Commit message: `phase 1: <task name>`. Reference this file.
- Never edit `docs/spec.md`. If it is ambiguous or wrong, stop and ask.
- No dependency outside the list below without asking.
- Do not build anything from the "Not in phase 1" list, even if it looks easy. Do not
  stub it into the UI either (no dead buttons, no hidden copy handlers).
- UI work is verified headlessly (`Runtime`, `--snap`, `--tree`), not by eye alone.
- All colours come from `src/theme/palette.rs` and nowhere else. All key hints come from
  the configured bindings.
- **Feed the skills as you learn.** Rune is pre-release and its API is not guessable. Every
  time you discover how something actually works — an element, a layout rule, focus
  routing, images/animation, headless `Runtime`, a trap — append it to
  `.opencode/skills/rune/SKILL.md` (API + a short working snippet), and put test-only
  discoveries in `.opencode/skills/testing/SKILL.md`. Write what compiled and passed, not
  what you assumed. The next model inherits those files; a phase-1 task is not done until
  its skill notes are updated.

## Toolchain

- Rust edition 2024, package `gif-search` (already scaffolded).
- `just`, `magick`, `wl-copy` are installed on this machine.
- Rune is a git dependency pinned to the `rev` in `.opencode/skills/rune/SKILL.md`, with
  the full `[patch.crates-io]` block copied from that skill. Read the skill before
  touching any UI.

## Allowed crates

| Crate | Why |
| --- | --- |
| `rune` (git, pinned) | UI framework |
| `serde`, `serde_json` | manifest/API types, fixtures |
| `toml_edit` | config read/seed/write preserving comments |
| `ureq` | blocking HTTP client for Klipy |
| `percent-encoding` | query and path encoding |
| `tempfile` (dev) | config/library tests |
| `rstest` or `insta` (dev, only if needed) | table tests / snapshot trees |

No async runtime, no `tokio`, no error-handling framework, no logging framework, no
`anyhow`/`thiserror` unless the plain `enum` error types get painful — ask first.

## Module layout

```
src/main.rs            startup order, rune::run, --version
src/cli.rs             arg parsing (query words, -v/--version)
src/config.rs          Config, load/seed/write, per_page clamp, env precedence
src/keybinds.rs        Action, Combo parse/match/render, duplicate detection
src/theme/mod.rs       Palette struct (roles) + accessors
src/theme/palette.rs   default hex values + hex parsing (ONLY colour literals here)
src/requirements.rs    PATH/tool detection, platform clipboard rule
src/klipy.rs           request building, response types, parser, GifSource trait
src/app.rs             AppState, Mode, view fn, key/text handlers
src/ui/grid.rs         responsive grid + selection + scroll
src/ui/footer.rs       binding hints + transient status
src/ui/modal.rs        reusable modal (message, input, link, buttons)
src/library.rs         LibraryItem + in-memory list (file-backed in phase 2)
```

Integration tests live in `tests/`. Fixtures live in `tests/fixtures/`. Pure logic is
tested with in-module `#[cfg(test)]` unit tests.

---

## Task 1 — build, lint, test plumbing

**Files:** `justfile`, `.githooks/pre-commit`, `.opencode/skills/testing/SKILL.md`

1. `justfile`:
   - hidden `[private] default` → `just --list` (bare `just` lists recipes, not itself);
   - `run`, `test` (`cargo test`), `lint` (`cargo fmt --check`, `cargo clippy -- -D warnings`,
     `cargo test --test no_hardcoded_colors`), `setup`, `install`, `uninstall`;
   - every recipe has a `#` comment (that is the `just --list` description);
   - recipes exit non-zero on failure, no `|| true`, no prompts.
2. `.githooks/pre-commit`: `#!/bin/sh` + `set -eu` + `just lint && just test`.
3. `just setup`: `cargo fetch`, `chmod +x` the hook and set `git config core.hooksPath .githooks`.
4. Replace `.opencode/skills/testing/SKILL.md` with the real conventions: test layout,
   `just test`, fixtures, headless `Runtime` usage, "no network in tests".

**Tests:** create `tests/no_hardcoded_colors.rs` now (task 6 fills it in) with a
`#[test] fn crate_has_no_hardcoded_colours()` that walks `src/**/*.rs` and currently
passes.

**Done when:** `just`, `just test`, `just lint` all run; `git commit` with a broken
formatting edit is refused by the hook; `git config core.hooksPath` is `.githooks`.

---

## Task 2 — Rune skeleton

**Files:** `Cargo.toml`, `src/main.rs`, `tests/ui_smoke.rs`

1. Add `rune` with the pinned `rev` and the full patch block.
2. `main.rs`: `rune::run(AppSpec::<AppState> { .. })` with a window titled `gif-search`,
   sized from `app::WINDOW_SIZE` (keep the value in that one constant; `main` and every test
   read it), one static view (title text + empty grid placeholder). Keep `--version` working
   before Rune starts.
3. Register headless scenes for tests (`scenes: &[("default", ...)]`).

**Tests first (`tests/ui_smoke.rs`):**
- `Runtime::new` renders one frame without panicking.
- `rt.find("search")` and `rt.find("grid")` resolve (stable keys exist).
- footer element exists and its text contains the rendered copy binding.
- `cargo test` passes with no `DISPLAY` / `WAYLAND_DISPLAY` set.

**Done when:** `just run` opens a window; `--snap /tmp/p1.png --size 1040x720 --settle`
renders; `--tree /tmp/tree.json` shows the search box, grid and footer. Record the working
dependency block, `AppSpec` shape and the headless `Runtime` pattern in the `rune` skill.

**Risk:** Rune is pre-release. If the pinned `rev` no longer compiles, report the exact
error before changing the revision. Do not silently bump.

---

## Task 3 — config: load, seed, write

**Files:** `src/config.rs`, `tests/config.rs`

Types: `Config { api_key: Option<String>, per_page: u32, colors: Palette, keybinds: Keybinds }`,
`ConfigError` (malformed TOML, unreadable, invalid colour, invalid binding, duplicate
binding), `Config::load(path) -> Result<Config, ConfigError>` and
`Config::load_with_env(path, env: &dyn Fn(&str) -> Option<String>)`.

**Tests first (`tests/config.rs`, `tempfile`):**
- missing file → file created and reloads to `Config::default()`; assert the `[colors]` and
  `[keybinds]` tables and every role/action name, with names and values pulled from
  `palette::DEFAULTS` / `keybinds::DEFAULTS` — never a literal default list.
- `KLIPY_API_KEY` beats the file value; the env value is never written into the file.
- missing `per_page` in an existing file is inserted with `config::DEFAULT_PER_PAGE`; file is
  rewritten.
- `per_page = 1` → clamped to `config::MIN_PER_PAGE`; `per_page = 999` → clamped to
  `config::MAX_PER_PAGE`; clamped value is persisted.
- comments and unknown keys survive the seed rewrite byte-for-byte around the inserted
  keys (assert on file contents).
- existing values are not overwritten.
- malformed TOML → `ConfigError::Malformed { path, .. }`, file untouched.
- `per_page = "24"` (wrong type) → error, not a silent default.
- two loads in a row do not duplicate keys or reorder the file.

**Done when:** the tests pass and `Config::load` is the only way the app gets settings.

---

## Task 4 — colours and theme

**Files:** `src/theme/palette.rs`, `src/theme/mod.rs`, `tests/theme.rs`

- `Palette` with roles `background`, `surface`, `text`, `muted`, `accent`, `danger`,
  `border`; each exposed as a typed colour, not a string, to view code.
- `palette.rs` holds the default hex table and the `#rrggbb` parser: that file is the only
  place a colour literal may appear.
- Invalid hex (`#12345`, `red`, `#GGGGGG`, 8-digit alpha) → `ConfigError::InvalidColour`.
- Missing role in the file → default inserted and persisted (same path as config seeding).

**Tests first:**
- `#1e1e2e` parses to the expected RGB triple; round-trips back to lowercase hex.
- every rejection case above is an error naming the role and the value.
- each role in the file overrides the default and reaches the view (headless assertion on
  a snapped frame or on `rt.state().config.colors.accent`).
- seeding inserts only the missing roles, leaving the rest untouched.

---

## Task 5 — keybindings

**Files:** `src/keybinds.rs`, `tests/keybinds.rs`

- `Action` enum for the 12 spec actions.
- `Combo { ctrl, cmd, shift, alt, key }` with `parse("ctrl+shift+enter")`,
  `matches(event)`, and `render()` (Linux `Ctrl+Shift+Enter`, macOS `⌃⇧↵`).
- `Keybinds` map: action → `Vec<Combo>`; defaults exactly as the spec table.
- A combo is a string or an array; both forms parse.

**Tests first:**
- every action has at least one default, and each default matches the event built from that
  same combo (`Keybinds::default()` / `keybinds::DEFAULTS` are the only source).
- an explicit combo matches exactly: `"ctrl+d"` matches Ctrl+D and not a bare `d` or
  `ctrl+shift+d` (one transform test, not a default assertion).
- duplicates across actions → `ConfigError::DuplicateBinding`, naming both actions.
- unknown action name in the file → error, not ignored.
- unknown modifier (`hyper+enter`) and unknown key (`enterprise`) → error naming the key.
- an explicit `ctrl+enter` renders as one glyph cluster on macOS (`⌃↵`) and `Ctrl+Enter` on
  Linux; never assert a default action's rendered string.

---

## Task 6 — colour linter

**Files:** `tests/no_hardcoded_colors.rs`

Walk every `.rs` file under `src/` (recursive, deterministic order) and fail when a file
outside `src/theme/palette.rs` contains:

- a hex literal: `#` followed by 3 or 6 hex digits;
- a colour constructor call: `rgb(`, `rgba(`, `hsl(`, `Color::hex`, `Color::rgb`.

Exemption list is exactly `["src/theme/palette.rs"]` — no globs, no per-line ignores.

**Tests first (self-tests inside the same file):**
- the scanner reports a temp file containing `#1e1e2e` and one containing `rgb(1, 2, 3)`;
- it does not report a temp file with a comment `// #1e1e2e` — comments are not paint;
- it reports the correct line number and file path;
- running it over the real `src/` passes.

**Done when:** temporarily adding `.fill("#ff0000")` in `src/app.rs` fails `just lint`, and
removing it passes.

---

## Task 7 — requirements check

**Files:** `src/requirements.rs`, `tests/requirements.rs`

Pure functions over an injected environment:
`Env { os, wayland, x11, path: Vec<PathBuf>, exists: fn(&Path) -> bool }` (or a trait), so
tests never depend on the real machine.

**Tests first:**
- Linux + Wayland + `wl-copy` on PATH → ok.
- Linux + Wayland without `wl-copy` → missing `wl-copy`, hint mentions `wl-clipboard`.
- Linux + X11 with `xclip` only → ok; with `xsel` only → ok; with neither → missing.
- macOS → clipboard satisfied regardless of PATH.
- missing `magick` → missing with `imagemagick` hint; a `magick` that exists but is not
  executable counts as missing.
- both missing → one report listing both, deterministic order.
- all present → `Ok(())`.

---

## Task 8 — reusable modal

**Files:** `src/ui/modal.rs`, `tests/modal.rs`

One component, one state type: `Modal { title, message, link: Option<Url>, input:
Option<String>, primary, secondary }`. Blocks the layer behind it; Escape is ignored
unless `secondary` exists; Enter submits when there is an input.

**Tests first (headless `Runtime`):**
- a plain message modal renders title and message; the layer behind receives no pointer
  events and no key events.
- an input modal: typing goes into the field, Enter calls the submit handler with the
  typed value.
- the link renders as a labelled control and is focusable (do not assert browser launch
  in tests; assert the URL is exposed to the handler).
- a secondary button dismisses; a modal without one cannot be dismissed with Escape.
- long messages wrap and do not push buttons out of the 1040×720 frame (`presented` rects).

---

## Task 9 — startup flow and API-key modal

**Files:** `src/main.rs`, `src/cli.rs`, `src/app.rs`, `tests/startup.rs`

Startup order, exactly: parse args → config load/seed → requirements → API key → home
screen or immediate search. `-v` exits before all of it.

**Tests first:**
- `cli::parse(["-v"])` → `Version`; `["--version"]` → `Version`.
- `["cats", "and", "dogs"]` → query `"cats and dogs"`.
- no args → `Home`.
- missing key (no env, no file) → mode `ApiKeyModal`, home screen not reachable.
- key in env or file → skips the modal.
- submitting the key writes `api_key` to the config file and leaves the modal, with no
  HTTP request performed (assert the fake source recorded zero calls).
- missing requirement → requirement modal lists the tool; the app does not proceed.
- query on launch → after startup the fake source received exactly that query at page 1.

---

## Task 10 — Klipy client and parser

**Files:** `src/klipy.rs`, `tests/klipy.rs`, `tests/fixtures/*.json`

Split transport from parsing: `GifSource { fn search(&self, q: &str, page: u32, per_page:
u32) -> Result<Page, KlipyError> }`; `HttpSource` implements it with `ureq`, `FakeSource`
in tests. `Page { items: Vec<GifResult>, has_next: bool }`,
`GifResult { id, title, thumb: Media, copy: Media }`.

**Tests first:**
- URL is `https://api.klipy.com/api/v1/{key}/gifs/search?q=…&per_page=…&page=…` with key
  and query percent-encoded (`q = "cats & dogs"`, key with `/`).
- `User-Agent` is `gif-search/<CARGO_PKG_VERSION>`.
- fixture with mixed `type` values keeps only `gif`.
- thumbnail uses `sm` (url, width, height); copy uses `md`.
- `md` absent → copy falls back to `sm`.
- `md` and `sm` both present but one has no `url` → fallback / skip as specified.
- incomplete item (no id, no title, no gif at all) is skipped, the rest of the page
  survives.
- `has_next: false` and `has_next: true` both map correctly; no inference from item count.
- empty `data.data` → empty page, no error.
- malformed JSON and HTTP 500 → `KlipyError` with a readable message.
- error messages never contain the API key (assert on the rendered string).

---

## Task 11 — app shell: search box, grid, footer

**Files:** `src/app.rs`, `src/ui/grid.rs`, `src/ui/footer.rs`, `tests/ui_shell.rs`

- `Mode { Home, Search, ApiKeyModal, ErrorModal }`; `AppState` holds config, palette,
  query, mode, items, selected, status, generation.
- Home screen: empty in phase 1 (library lands in phase 2), grid renders `state.items`
  which tests populate directly.
- Grid: accounts for width, `250×190` cells, 6 px gutters, 8 px padding, 2 px accent
  border on selection; columns = `max(1, floor((w + gutter) / (250 + gutter)))`.
- Footer: 1 px `border` top border; hints built from `keybinds.render()`; status replaces
  hints temporarily.

**Tests first:**
- at 1040 px the grid computes 4 columns; at 500 px it computes 1; at 1300 px it computes
  more than 4.
- selection moves with `h`/`j`/`k`/`l` and arrows, clamps at both ends, and never moves
  while the search field has focus.
- footer shows configured bindings, not hard-coded text: change `copy` to `"ctrl+c"` and
  the rendered footer changes.
- status text replaces hints, then reverts after its timeout (advance frames).
- typing in the field filters the seeded item list case-insensitively; clearing restores
  all; selection clamps when the filter shrinks the list.
- filter matching uses title, and never calls the fake source.

---

## Task 12 — search, focus handoff, pagination

**Files:** `src/app.rs`, `tests/ui_search.rs`

**Tests first (fake source, no network):**
- Enter with `"cats"` → `Searching “cats”…` in the footer, one request, page 1.
- results replace the grid and focus moves to the grid afterwards.
- a second Enter with a new query replaces items instead of appending.
- responses carrying an older generation are dropped (simulate out-of-order completion).
- search failure → `Search failed: …` in the footer, focus stays in the search field.
- `has_next: true` + bottom row visible → exactly one extra request for page 2; items
  append.
- `has_next: false` → no further request however far you scroll.
- empty page 1 → `No results.`; empty page 2 → pagination stops, hints return.
- blank query + Enter → no request, still home.
- emptying the field in search mode returns to home without a request.

---

## Task 13 — packaging and manual pass

**Files:** `justfile`, `README.md`

- `just install`: release build → `~/.local/bin/gif` (or documented target), plus
  `~/.local/share/applications/gif.desktop` pointing at it.
- `just uninstall` removes both, idempotently.
- README: Klipy-only provider, API-key flow, ImageMagick + clipboard requirements,
  `just` commands, and a link to `docs/keybinds.md` for bindings (do not copy values or
  repeat behaviour that lives in code).

**Done when:** `just install && gif --version` works, `gif` launches from the desktop
entry, `just lint` and `just test` are green, and the app has been run by hand with a real
key: home grid, filter, Enter search, pagination, Esc to home, Esc to quit.

---

## Test inventory (phase 1)

| Area | Kind | Where |
| --- | --- | --- |
| arg parsing, `--version` | unit | `src/cli.rs` |
| config seeding/merging/clamping/errors | integration | `tests/config.rs` |
| hex parsing, role overrides | unit + integration | `src/theme/*`, `tests/theme.rs` |
| binding parse/match/render/duplicates | integration | `tests/keybinds.rs` |
| colour linter + its self-tests | integration | `tests/no_hardcoded_colors.rs` |
| requirement detection (injected env) | integration | `tests/requirements.rs` |
| modal behaviour | headless | `tests/modal.rs` |
| startup order, key modal | headless + unit | `tests/startup.rs` |
| Klipy URL/parse/fallback/errors | integration (fixtures) | `tests/klipy.rs` |
| grid columns, selection, filter, footer | headless | `tests/ui_shell.rs` |
| search, focus handoff, pagination | headless (fake source) | `tests/ui_search.rs` |
| smoke render | headless | `tests/ui_smoke.rs` |

No test may hit the network, need a display server, or depend on the developer's real
`~/.config` / `~/.local/share`. Config and library paths are always injected.

## Not in phase 1

- Copy actions, clipboard payloads, `wl-copy`/`xclip`/`pbcopy` invocation.
- ImageMagick compression, first-frame WebP, `manifest.json`, library directory writes.
- Import screen, delete/pending-delete, animation pause, scroll-offset preservation.
- macOS binary packaging and the Windows work.
- Any library or copy tests listed in `spec.md` under Testing — those land with their
  feature.

## Skill updates (required, per task)

A task is not complete until what it taught you is written down for the next model. Append
to the existing skills; do not rewrite them from scratch, and never delete a verified note.

| After task | Record in | What |
| --- | --- | --- |
| 1 | `testing` skill | real test layout, `just test`, fixture dir, "no network / no display / no real home dir" rules |
| 2 | `rune` skill | pinned dependency block that compiled, `AppSpec`/`App` shape, `Runtime` construction, `--snap`/`--tree`/`--scenes` invocations |
| 4, 6 | `rune` skill | how colours are actually applied (paint APIs, conversion from `#rrggbb` to Rune's colour type), border-with-no-layout-width rule |
| 5, 11 | `rune` skill | focus routing for a text field vs a grid, key event shape, `on_key`/`on_key_capture`, focus handoff and footer re-render gotchas |
| 8 | `rune` skill | overlay/blocking-layer pattern, modal input + Enter submit, disabling background events |
| 11, 12 | `rune` skill | responsive layout maths in Rune, scroll viewports, `virtual_rows`/`virtual_items`, animation or image elements, `Latest<T>`/`task::spawn` for the search request |
| any | `rune` skill | every trap hit: patches not used, key collisions, zero-height flex/scroll, `poll` spamming, anything that cost more than a few minutes |

Notes must be short: the API call, one snippet that compiled, the constraint. No essays.

## Definition of done

1. Every checkbox in tasks 1–13 is satisfied.
2. `just lint` and `just test` pass in a clean clone with no display server.
3. `cargo test` runs without network access (enable `--offline` in a spot check).
4. `--snap`, `--tree` and `--scenes` output inspected, not just generated.
5. No colour literal outside `src/theme/palette.rs`; no key hint typed by hand.
6. One commit per task, labelled `phase 1: …`.
7. `rune` and `testing` skills contain every verified API fact and gotcha phase 1 hit, so a
   fresh model does not have to rediscover Rune.
