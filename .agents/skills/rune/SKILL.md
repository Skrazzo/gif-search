---
name: Rune UI
description: Use whenever writing, changing, or debugging any UI in this project. Covers the Rune native UI framework (https://github.com/anomalyco/rune) — dependency pinning, app/view structure, elements, layout, state, input, lists, text, images, motion, and headless verification.
---

# Rune (native Rust UI framework)

Rune is a GPU-rendered, retained-mode Rust UI framework with its own renderer, layout
(Taffy), text (Parley), and spring animation. It is pre-release: pin a `dev` revision and
expect `dev` to move.

- Repo: <https://github.com/anomalyco/rune>
- Core docs: <https://github.com/anomalyco/rune/blob/dev/crates/rune/README.md>
- Examples index: <https://github.com/anomalyco/rune/blob/dev/examples/README.md>
- Components (`rune-kit`): <https://github.com/anomalyco/rune/blob/dev/crates/rune-kit/README.md>
- CLI (`rune new`, `rune dev`, `rune check`): <https://github.com/anomalyco/rune/blob/dev/crates/rune-cli/README.md>

When the local examples are more useful than the remote docs, read the checkout Cargo already
made at the pinned revision — it is the exact code you compile against:

```sh
RUNE_SRC=$(ls -d ~/.cargo/git/checkouts/rune-*/4f424e3)
grep -rn "pub fn cursor" "$RUNE_SRC/crates/rune/src"
sed -n '1,120p' "$RUNE_SRC/examples/hello/src/main.rs"
```

Prefer `examples/hello` (smallest app), `examples/settings` (full window, menus), and
`examples/kit-gallery` (every component) over inventing API.

## Depending on Rune

Copy the pin below into the workspace root. Cargo does **not** inherit
`[patch.crates-io]` from a dependency, so every patch entry must repeat the exact same
`rev` as the `rune` dependency. When bumping, re-read Rune's root `Cargo.toml` at the new
`rev` and copy its full patch list.

```toml
[dependencies]
rune = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }

[patch.crates-io]
winit = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
sctk-adwaita = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
parley_engine = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
wgpu-hal = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
naga = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
accesskit_windows = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
accesskit_macos = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
accesskit_atspi_common = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
accesskit_unix = { git = "https://github.com/anomalyco/rune", rev = "d28e096a72bceefade9ecea78a804d728832c6d2" }
```

Keep `winit`/`sctk-adwaita` and `accesskit_atspi_common`/`accesskit_unix` patched together.

- **Linux build packages:** `libxkbcommon`, `libwayland-client` (Arch: `pacman -S libxkbcommon wayland`).
  Wayland-only apps can set `default-features = false` on `rune` to drop X11 linkage.
- **macOS:** call `rune::prewarm_gpu()` first in `main` to prewarm shaders. This repo calls it
  under `cfg(target_os = "macos")` before argument parsing; the function itself is
  cross-platform, so a Linux build omits it. `just install` also writes
  `~/Applications/gif-search.app` there (see README).
- **Visual check without a display:** debug builds embed `--snap`, `--tree`, `--script`,
  `--list-scenes`, `--trace`. Release builds need `features = ["tooling"]`.
- **Windows:** MSVC toolchain only needs the VS C++ build tools.

## App shape

An app is plain Rust: a state struct, a `view` function, queued handlers, and
`rune::run`/`App`.

```rust
use rune::tok::{self, motion, type_};
use rune::{AppSpec, Cx, El, col, el, text};

#[derive(Default)]
struct State { on: bool }

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true); // true = dark
    let label = text(if s.on { "Lights on" } else { "Lights off" })
        .font(type_::TITLE).color(t.text);
    let switch = el()
        .key("switch")                 // stable identity across commits
        .role("switch").label("Lights").checked(s.on) // accessibility
        .focusable(true)
        .size(38.0, 22.0).radius(11.0)
        .fill(if s.on { tok::accent(0, true) } else { t.control_off })
        .motion(motion::SNAPPY)
        .on_press(|s: &mut State| s.on = !s.on);
    col().w_full().h_full().center().gap(16.0)
        .fill(t.bg).child(label).child(switch)
}

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("on", |s| s.on = true)], // headless test scenes
        ..AppSpec::new("Hello", (320.0, 200.0), State::default, view)
    });
}
```

Key rules:

- `view` takes `&State` and returns a new `El` tree each commit. Do not hold element
  values in state.
- Handlers (`on_press`, `on_key`, `on_drop_files`, …) take `&mut State` and are **queued**;
  they run between frames, then `view` re-runs. Mutate state only there.
- Give interactive or reorderable elements a stable `.key("...")`. Scope keys with
  `"parent/child"` so they don't collide with component internals.
- Use `App` (instead of the `AppSpec` shorthand) for `on_ready` (defer network / disk
  startup after frame 1), menus, global shortcuts, multiple windows, and app lifetime
  options. Read `crates/rune/README.md` before reaching for these.
- Keep window geometry in one exported constant (`app::WINDOW_SIZE` here); `main` and every
  test's `Runtime::new` use it, never a repeated `(1056.0, 720.0)` literal.
- If you need a GPL-free set of ready-made controls, add `rune-kit` (buttons, inputs,
  markdown, virtual lists). Its `Kit`/`Button` components are themable.

### macOS window chrome (verified, phase 4)

`AppSpec` cannot set `Chrome` or `Titlebar`; build the app with `App` instead:
`App::new(spec).titlebar(Titlebar::new(28.0).controls(false)).run()` hides the traffic lights
while keeping the full-size content view. That mode makes the window drag-regions-only, so mark
an existing band such as the header row `.window_drag()` — hit targets inside it keep their
presses, and no extra spacer above the header is needed. A stock titled window instead is
`App::new(spec).chrome(Chrome { full_size_content: false, ..Chrome::DEFAULT }).run()`.

## Layout

Taffy 0.15 Flexbox + CSS Grid. Every element defaults to `display: flex`,
`position: relative`, `flex-shrink: 0`, `box-sizing: border-box`; `col()` is a column,
`row()`/`el()`/`text()` are rows.

- Sizing: `.w(..)`, `.h(..)`, `.w_full()`, `.h_full()`, `.size(w, h)`, `.min_h(..)`,
  `.grow(g)` (`flex: g 1 0`), `.gap(..)`, `.pad(..)`, `.center()`, `.absolute(x, y)`.
- `.grow()` sets `flex-basis: 0`: a grown `.scroll(..)` inside an unbounded auto-height
  column collapses to zero. Bound the ancestor height (`.h(..)`/`.h_full()`) and put
  `.min_h(0.0)` on every intermediate flex column above the scroll viewport.
- Truncation: `.shrink()`, `.truncate()`, `.truncate_middle()`, `.truncate_head()`,
  `.truncate_fade()`.
- Overlays: `.anchored*` (popovers, menus), `.sticky_top` / `.sticky_bottom` headers.
- Paint: `.fill(color)`, `.radius(r)`, `.border(..)` (zero layout width unless
  `.border_layout()`), `.shadow(..)`, `.clip_soft(r)` / `.clip_rounded(r)`.

## Text and input

- Static/markup text: `text("...")` with `.font(..)`, `.color(..)`, `.wrap(..)`,
  `.truncate()`.
- Text fields: use `text_input(...)` / `TextEdit` (from `rune::text` / `rune-edit`) for
  search boxes and forms. A field can take focus, IME input, and `on_submit`. Don't
  fake a field with a `text()` element.
- Focus: `.focusable(true)` on custom controls; tab navigation is built in. `Enter`
  activates `press_on_return()` items or a `default_button()`; a focused field with
  `on_submit` keeps `Return` for itself.
- Keyboard routing (first match wins): active IME → `App::on_key_capture` →
  `key_layer` → `on_key_preview` → `on_key` (focused, innermost-first) → default button
  → field `on_input_key` → unfocused `App::on_key` → built-in navigation (Tab, arrows,
  Space, Return, Escape) → focused editor → focused `App::on_key`.
- Global shortcuts: `App::on_key_capture` or `App::shortcuts`. Per-widget: `.on_key(..)`.
  Use `.on_key_any` when only one focused element should react.
- Clipboard: read/write via `ClipboardContent` and `Tx::copy`; see
  `examples/rich-clipboard` for text/HTML/RTF and copy payloads.
- Accessibility comes from `.role(..)`, `.label(..)`, `.checked(..)`, `.expanded(..)`,
  slider ranges, and `.key(..)` as the automation id. Icon-only buttons need `.label(..)`.

## Lists, scrolling, and images

- Scroll viewport: `.scroll(ScrollSpec::..)`. Read `examples/todo` (short list) and the
  `Lists` stories in `examples/playground`.
- Long/unbounded lists: `El::virtual_rows` (visible rows + overscan) or
  `El::virtual_items` for a custom canvas. Do not build hundreds of offscreen elements.
- Images: `Pixels` for raw RGBA buffers updated without re-running `view`,
  `ImageCache` for loading/decoding/scaling, `El::image(..)`/surface elements for
  painting. For animated or video content, `rune-media` provides `Player`, `Thumbnails`,
  and `NativeSurface` (zero-copy video). Check `examples/shapes`, `examples/video-tiles`,
  and `crates/rune/README.md` for the exact element calls before writing image code.
- Off-thread work: `rune::Latest<T>` (debounced latest-wins requests, e.g. search),
  `rune::task::spawn`, `rune::task::serve`. Never block `view`.
- This repo's own background work (media file reads, the startup optimisation) is a plain
  `std::thread::spawn` that calls the app's `rune::Waker` (`Arc<dyn Fn() + Send + Sync>`, from
  `AppSpec::setup`; `Media::waker()` hands it out) when done. Without the wake, an idle app runs
  no frame and `poll` never sees the result. `poll` drains it with `mpsc::Receiver::try_recv` and
  applies it on the UI thread, so only the UI thread writes the manifest.

## Motion

- Springs: `.motion(motion::SNAPPY)` or `Spring::new(duration, bounce)`. Retargeting
  preserves position and velocity.
- `Tx::instant()` snaps a state change with no animation; use it for startup state.
- Respect Reduce Motion: it is handled by the framework (spatial travel becomes a fade),
  so prefer spring/transition APIs over hand-rolled timers.

### Windows window chrome and placement

Use `Titlebar::controls(false)` with the existing header's `.window_drag()` region.
Rune keeps the native resize edges and window menu with this custom frame.
The Windows entry point uses `run_windows` to choose a display before creating
the window, using physical coordinates for the pointer, work area, and size.
Rune's Windows `.centered()` centers on the window's existing display and
uses a quarter of the spare height above it.

### Looping rotation (verified, phase 4)

`El::rotate_motion(anim)` takes an `Anim`, which has only curve/delay/blend/velocity/token: it
is a one-shot transition between `.rotate` values and **cannot loop**. A forever-turning element
uses `.looping(rune::LoopSpec::rotation(period))` instead: the renderer adds `phase * TAU` each
period on the shared clock, so `ElementInfo.loop_phase` is `Some(..)` and advances every frame
. It is renderer-owned, so it stops when the element is not drawn. There is no arc primitive:
an arc is a `canvas_with(|[w, h], _| Shape::new().stroke(points, width, color))` polyline. The
app no longer has a spinner: the old one drew a half ring on purpose, which read as a broken
semi-circle in the real app, so pending cells now show the text `Loading...`
(`grid::loading_key`, `loading-<cell key>`, ignored by the `cell-` test filters).

### Off-screen animations (verified, phase 4)

Rune advances loops and motion only while the renderer draws the element, so an off-screen
element does not keep the frame clock busy even if it is still in the tree. Measured headlessly:
the animated selected cell sets `Runtime::animating`; after scrolling it
out of a 200-file library and settling, `animating` is false and `stats.commits` stays flat
across 30 idle frames (`tests/ui_media.rs`, `scrolled_away_animations_stop_and_idle_frames_do_not_commit`).
No app-side pause timer is needed. The media window (`requested()`) is still the guard against
*requesting* off-screen decodes, and `Loading...` is built only for on-screen cells.

## Verifying UI work (do this before claiming done)

Debug builds expose a headless CLI on the built binary:

```sh
cargo build
B=target/debug/gif-search
$B --list-scenes
$B --snap /tmp/ui.png --size 1056x720 --settle          # render to PNG
$B --tree /tmp/tree.json --settle                       # element/layout/a11y tree
$B --script script.json --frames 24 --every 3 --strip /tmp/strip.png
```

`--tree` **takes the path as its value**: `--tree --scene home` consumes `--scene` as the
output filename and silently creates a file called `--scene`. Always pass a path, and put
`--tree /tmp/tree.json` after flags whose values are separate (`--scene`, `--size`).

Then actually look at the PNG (open the file) and inspect the tree for the elements you
expect. `--tree` also includes the accessibility tree, so it catches missing `.label`/
`.role`, focus issues, and zero-size layout (a common flex/scroll bug).

Headless integration tests need no display server:

```rust
use rune::{Env, Runtime};

let mut rt = Runtime::new(State::default(), view, (1056.0, 720.0),
    Env { system_dark: true, scale: 2.0 });
rt.frame(0.0);
let (x, y) = rt.find("search").unwrap();
rt.pointer_down(x, y);
rt.pointer_up(x, y);
for _ in 0..6 { rt.frame(1.0 / 60.0); }
assert_eq!(rt.state.query, "cats");
```

`Runtime::find`, `pointer_down`/`pointer_up`, key/text input helpers, `presented`
(layout rects), and `accessibility_action` cover interaction tests. `cargo test` runs
without a window. Headless runs skip `on_ready` unless `--realtime` is passed.

## Verified in this repo (rev d28e096a, phase 3)

The dependency block at the top of this file compiles as written at that rev (2026-12).
`cargo build` links winit/wayland/xkbcommon fine on Arch, and `just install` builds and
writes the app bundle on macOS.

`AppSpec` (from `rune::tooling`, re-exported as `rune::AppSpec`):

```rust
rune::run(AppSpec::<AppState> {
    scenes: &[("default", |_| {})],           // &[(&str, fn(&mut S))]
    ..AppSpec::new("gif-search", (1056.0, 720.0), AppState::default, app::view)
});
```

`AppSpec::new(title, size, init, view)`; `view: fn(&S, &mut Cx<S>) -> El`. The headless CLI
is present automatically in debug builds. Verified commands on our binary:

```sh
target/debug/gif-search --list-scenes
target/debug/gif-search --snap /tmp/p1.png --size 1056x720 --settle
target/debug/gif-search --tree /tmp/p1-tree.json --size 1056x720 --settle
```

`--tree` writes JSON with `elements` (key, role, text, rect, …) plus the accessibility tree.

Headless `Runtime` for tests (needs a `src/lib.rs` so integration tests can import the view):

```rust
use rune::{Env, Runtime};
let mut rt = Runtime::new(AppState::default(), view, (1056.0, 720.0), Env::new(true, 2.0));
rt.frame(0.0);
assert!(rt.find("search").is_some());
let hint = rt.elements().into_iter()
    .find(|e| e.key.as_deref() == Some("footer-hints"))
    .and_then(|e| e.text).unwrap();
```

`Runtime` fields/methods used: `rt.state`, `rt.viewport`, `rt.frame(dt)`, `rt.find(key)` (point),
`rt.presented(key)` (`([f32;4], f32)`), `rt.elements()` (`ElementInfo { key, role, label, text, rect, .. }`).
Input: `rt.pointer_down/up(x, y)`, `rt.key(KeyEvent { key: Key::Text("a".into()), mods: Default::default() })`,
`rt.wheel(x, y, dy)`. Keys: `Key::Enter`, `Key::Escape`, `Key::Left`, `Key::Text(..)`;
`Mods { ctrl, cmd, shift, alt }`.

## Keys and modifiers (verified)

- `rune::KeyEvent { key: rune::Key, mods: rune::Mods }`; `Mods { shift, cmd, alt, ctrl, logo }`.
  Off macOS a physical Ctrl sets **both** `ctrl` and `cmd`, so combo matching must not require
  `cmd == false` there.
- Typed characters arrive as `Key::Text("h")`; primary-modifier chords may arrive as
  `Key::Command('h')`. Match both. Named keys: `Key::Enter`, `Key::Escape`, `Key::Left/Right/Up/Down`.
- Tests synthesise keys with
  `rt.key(KeyEvent { key: Key::Text("cats".into()), mods: Mods { ctrl: true, ..Default::default() } })`.
- Our `keybinds::Combo::render_on(Platform)` keeps Linux/macOS rendering testable from any host;
  `render()` picks `Platform::current()`.

## Colours (verified)

- Rune `Color` is linear sRGB `{ r, g, b, a: f32 }`, `Copy + PartialEq`. `rune::color::hex(s)`
  parses `#rgb`/`#rrggbb`/`#rrggbbaa` to linear; it is **not** public as `Color::hex`.
- `color.hex()` returns `#rrggbbaa` in sRGB; `rune::color::srgb_encode/decode` are public.
  Our `src/theme/palette.rs` pre-validates exactly six digits, then uses
  `rune::color::hex`, and renders back with `color.hex()[..7]`.
- Views take colours from `state.config.colors` (a `theme::Palette` of typed `Color`s); no
  `tok::theme` in app code. Tests assert `ElementInfo.fill` and `ElementInfo.text_color`
  against the palette after `rt.frame(0.0)`.

## Element API facts verified at this rev

- Text field: `text_input(&state.edit, type_::BODY)` — actually `.key("search")`,
  `.label("Search")`, `.placeholder("Search GIFs", color)`, `.single_line()`,
  `.on_edit(|s: &mut S| &mut s.edit)`, `.on_submit(|s, tx| ..)`. Needs a `rune::TextEdit` in state.
- `type_` only has `BODY`, `LABEL`, `SECTION`, `TITLE`, `MONO_CAPTION` (no `CAPTION`).
- `ScrollSpec` has **no** `Default`: use `ScrollSpec { stick_bottom: false }` or
  `ScrollSpec::stick_bottom()`.
- Border: only `.border(width, color)` (all sides, zero layout width). There is no
  `.border_top`; a 1 px footer rule is a separate `el().w_full().h(1.0).fill(border)`.
- `.fill(...)` and `.color(...)` take a `Color`, never a string; a hard-coded `"#rrggbb"`
  simply will not type-check, and the colour linter catches strings/constructors anyway.
- `tok::theme(dark)` gives `bg, card, text, text_secondary, separator, …`. Phase 1 uses it only
  as scaffolding until the palette lands.

## Images in the grid (verified at this rev, phase 2)

- Create the cache once in `AppSpec::setup`: `setup: Some(app::setup)` and
  `pub fn setup(state: &mut AppState, waker: rune::Waker) { … Media::new(waker) … }`.
  `Runtime` has no setup hook, so headless tests call `app::setup(&mut state, Arc::new(|| {}))`
  before `Runtime::new`. The app wraps the cache in `ui::media::Media`; see the media-window
  notes below.
- A local animated handle is `ImageCache::file_scaled_with_limits(path, size_pt, scale, limits)`
  (see "Animations at cell size" below). **`ImageCache::url` is web-only**: on native it errors
  with "only web fetches URLs; on native fetch the bytes and call `ImageCache::load`". Download
  the `sm` thumbnail through `GifSource::download`, then paint
  `cache.load_scaled_with_limits(bytes, size_pt, scale, limits)`. Klipy's thumbnails can be ~1 MB
  animated GIFs, so headless snaps may still show the placeholder before the decode worker
  finishes. Size and scale are part of the content key, so the view and a test must pass the
  **same** size and scale to share one decode. This repo exposes one entry point per use:
  `media.local_image(path, size_pt, scale)` at `grid::image_side(state.grid_width, state.config.grid_min_side)` for grid cells
  (home, search and import share one grid, so there is no second size).
- Paint with `el().size(w, h).pixels_fit(image.pixels(), SurfaceFit::Fill)`. Size the element to
  the source aspect ratio yourself (`fit`), then `rt.presented(key)` asserts the real ratio;
  `SurfaceFit::Fit` letterboxes inside an element rect and hides the painted ratio. Grid cells do
  the opposite on purpose: always the full `grid::image_side(width, min_side)` square with `SurfaceFit::Fit`, so a
  pending and a decoded image occupy the same rect and never jump from crop to contain. `ElementInfo` has no fit-mode field, so
  `tests/ui_images.rs` guards the grid's `Fit` by scanning `src/ui/grid.rs`.
- Readiness: `Image::size()` is `None` while pending and on error; `is_ready()` is true for both
  a successful decode and a failed one, so check `error().is_none()` as well. `wait()` blocks in
  a test and returns the decoded `[w, h]`; it is only for tests/fixtures.
- Decode timing gotcha: dropping the last `Image` handle releases the cache entry. A test that
  waits on its own handle then drops it before `rt.frame` makes the view request a fresh,
  still-pending decode and the image never appears. Keep the handles in a `Vec` alive across
  `rt.update(..); rt.frame(0.0);`, then drop them.
- Animated GIF/WebP/APNG decode on the cache worker; `Image::is_animated()` is the observable
  framework fact. Frames advance only while the element is drawn in a shown window (off-screen
  cells pause) — that is Rune behaviour; do not build a timer or a manual pause in app code.
- Keep a `pixels_fit(image.pixels(), ..)` element in the tree while an image is pending **only**
  if no handle is retained: its Pixels keep the decode alive, and a pending image that paints
  nothing and is dropped restarts forever. With the retained decode LRU in `media.rs` the cell
  instead shows `Loading...` until `Image::is_ready()`, and `poll` calls
  `Media::take_decodes_landed()` so the view re-runs and swaps the text for the image.
- `rt.presented(key)` samples the animated spring, so after a pending→ready size change it reads
  an in-between rect for several frames. Either call `rt.update(|_, tx| tx.instant())` before
  the commit (works in tests) or advance until settled. The manual `--snap` needs
  `--frames 12 --at 0.2` (one frame is captured before the decode worker finishes).

### Media window (verified, phase 3)

- Only attach an image handle to cells inside the visible window. Handles are cheap per frame
  but every animated handle starts a decode of the GIF's frames (`ImageCache::file` and
  `ImageCache::load` decode every frame at full resolution); 200 attached cells stall the cache
  workers even though the extras are off screen.
  Build all cells but pass `None` (empty box; the caption still names it) outside the window.
- Track the scroll offset through `.on_layout` on the **content** (`grid-cells`) and the
  viewport (`grid`): the content's window `rect[1]` moves by the scroll, so
  `scroll_y = (grid_top - content_y).max(0.0)`. `on_layout` dirties the view, unlike
  `El::on_scroll_offset`, which is a live-only callback with no state or `Tx` (use it only for
  live values such as scroll bars). The grid viewport's own `rect[3]` is the viewport height.
- One overscan row **below** the viewport keeps a crawl from decoding a row late without
  keeping the row above alive: scrolling one row drops the first row from the window.
- Fetch remote thumbnails from `poll`, never from `view`: the view records at most one URL in
  the media object, `poll` downloads it and stores the bytes, and the next commit paints
  `cache.load_scaled_with_limits(bytes, ..)`. A failed URL is remembered so it is not retried and keeps the title.
- **Still frames are free of frame decoding.** `ImageCache::load_scaled(bytes, size_pt, scale)`
  decodes only the first frame when given a size (the animation path is skipped), so a
  still cell costs one frame, not every frame. `ImageCache::file` ignores the size and decodes
  every frame, which is the cost to avoid for off-selection cells. Verified on a 3.5 MB,
  40-frame GIF: 200 cells at `file` used ~14 s CPU in a 600-frame headless run; the selected
  animated cell plus still cells used ~3.6 s (the empty-library floor was ~0.9 s).
- **Animations at cell size (verified at this rev, phase 4).** `ImageCache::load` and
  `ImageCache::file` decode every frame at source size, each with a mip chain
  (`w * h * 16 / 3` bytes a frame): 34 MiB of library GIFs decoded to 1.5 GiB. The animated paths
  use `load_scaled_with_limits` / `file_scaled_with_limits` with
  `ImageLimits::new().with_stream_animations_over(bytes)` (`rune::ImageLimits`). The scaled loads
  fit `size_pt` square at `scale` (cap `ceil(size_pt * scale)` px, never upscaled, so the 80×80
  fixtures keep their size). Without the streaming limit a scaled load shows frame 0 only
  (`is_animated()` false); with it the load animates. An animation whose decoded frames at the
  output size fit `bytes` stays fully decoded; a larger one keeps frame 0, the encoded bytes and
  at most two decoded frames, decoding the rest on Rune's shared `rune-anim` thread as it plays
  (trading CPU for memory). A 24-frame 600×600 GIF at scale 2 decodes to 500×500 and reports
  ~1.36 MB in `decoded_bytes()`, against ~46 MB at full size
  (`a_large_animation_animates_at_cell_size_without_holding_every_frame`). The threshold and its
  measured trade live on `media::STREAM_ANIMATIONS_OVER`.
- `load_scaled` takes bytes, so the file must be read first. Read it on a background thread,
  store it in a bounded map, and call the app's waker when the read finishes. `poll` checks
  a `landed` flag and returns changed, so the view re-runs and paints the still. Reading in
  `view` or `poll` blocks the UI.
- Rune hashes the full byte array on every `load_scaled` call (blake3, before the cache
  lookup). Keep the returned `Image` handle per path and scale and reuse it in the view
  instead of calling `load_scaled` on each commit.
- Every cached file is keyed with a `Stamp` (length and mtime, from `fs::metadata`). A file
  replaced under the same name gets a new stamp, so the old bytes and still are not reused.
  A missing file (no metadata) is never read. A read that fails is remembered against its
  stamp: it is retried only once the file changes.
- `ImageCache::file` and `file_scaled_with_limits` share handles by path too: while an old
  handle is alive, a new request for the same path returns the old picture. Once every handle is
  dropped, a new request decodes the new file (checked: an 80×80 file replaced by a 60×100 one).
- Bounded maps use `Fifo` in `media.rs` (oldest inserted is evicted). Clearing the whole map
  at a limit drops every visible handle and makes the cells blink.
- Animated local decodes and remote thumbnails live in a separate LRU of `Image` handles keyed
  by path/URL and decoded pixel size (`ceil(size_pt * scale)`, as Rune keys it, so one file drawn
  at two sizes never collides), bounded to `DECODE_BUDGET_BYTES` (128 MiB) by `Image::decoded_bytes()`.
  Eviction drops the least recently used handle the last view did not request.
  `Media::decodes()` counts fresh decodes only, so
  scrolling away and back must leave it unchanged. A changed file `Stamp` removes the stale handle
  before asking Rune again; otherwise Rune would hand back the old picture while our handle is
  alive. Drop the cloned handle *before* the `file_scaled_with_limits` call: a clone still alive when
  the decode is requested is enough to get the old picture (the replaced-animated-file test caught
  exactly this).
- **Never evict a handle a visible cell still wants.** Dropping it makes the next view decode
  it again, the landed decode re-runs the view, and that evicts another visible cell: an endless
  decode loop (measured: 384% CPU on a search page needing ~200 MB against the 128 MiB budget).
  So the budget is not checked inside `get`/`insert`: early in a commit, visible cells not yet
  requested look stale. Each handle records the commit that last requested it, and
  `take_decodes_landed` (run by `poll`, between commits) sweeps only handles the last commit did
  not request. It skips when no handle was requested since the last sweep, because `poll` runs
  every frame but the view only when dirty. Pending decodes report 0 bytes; once they land the
  view re-runs and the next sweep checks the budget again.
- `take_decodes_landed` detects a landing by `Image::id()`: a retained handle (animated or still)
  ready now that was not ready on the last call. Never compare a count of ready handles: a sweep
  that evicts one ready handle while another lands leaves the count unchanged, and that cell
  keeps `Loading...` until some other event repaints
  (`a_decode_landing_in_the_sweep_that_evicts_another_still_repaints`).
- `tests/single_media_path.rs` scans `src/**/*.rs` and fails on `ImageCache::`, `.file(`,
  `.file_scaled`, `cache.load(`, `.load_scaled` and `on_scroll_offset` outside
  `src/ui/media.rs`; put all decode/fetch code there and leave a planted call in `src/app.rs`
  once to confirm the scan is live.

## Delete arming and paint colours (verified, phase 3)

- A handler that needs the frame clock uses `tx.clock()` (seconds), so `on_key` can set
  `status_until = tx.clock() + 2.0` without waiting for `poll`. The `poll` timeout then clears
  both the arm and its footer message.
- `ElementInfo.border_color` is the **presented** colour: a colour change springs, and after
  one frame it is a blend of the old and new roles (and `tx.instant()` did not settle it in
  our test). Advance ~20 frames and compare channels with a small tolerance, or assert the
  colour is nearer the target role than the old one; exact `assert_eq!` fails mid-spring.
- **`.border(..)` paints inside the element and takes no layout room**, so a 2 px border on a
  box with 4 px padding leaves only 2 px visibly clear round the content even though the tree
  still reports a 4 px inset. The cell's selection (accent) or armed (danger) colour is therefore
  a separate ring element, `grid::ring_key` (`ring-<cell key>`): `.absolute(-RING, -RING)` inside
  the box (absolute positions are relative to the parent's padding box, whose origin is the
  box's own corner when the box has no layout border), sized `side + 2 * RING`, radius
  `RADIUS + RING`, `border(RING, colour)`. It exists only while selected or armed; assert its
  `border_color`, and `find(ring_key).is_none()` for other cells. `El::outline` would draw the
  same ring but is not in `ElementInfo`, so it could not be tested.

## File drops (verified, phase 3; import is drop-only in phase 4)

- Drop target: `.on_drop_files(|s: &mut S, files: &[PathBuf], tx: &mut Tx| …)` plus
  `.accepts_files(|path| …)` or `.accepts_extensions(&["gif", "webp"])`. `accepts_*` filters
  **before** the handler, and a drag with no accepted file passes the element over (an
  unsupported drop never reaches the app).
- Headless drop: `rt.drop_files(paths, Some((x, y)))` at `rt.find(drop_key)`; advance a couple
  of frames before asserting. Drop coordinates are the element centre.
- **Wayland file managers send Move, not Copy.** A copy-only target gets `set_actions(COPY,
  COPY)` but Hyprland keeps reporting `wl_data_offer.action(MOVE)`; Rune only delivers a drop
  whose reported action is in the actions the target advertised, so a default `.on_drop_files`
  target silently refuses Dolphin/HyprFM drops (`hover true`, then `leave`, no drop). Advertise
  both and prefer Copy:
  `DropFeedback::copy().accepts(DragOperations::COPY | DragOperations::MOVE).prefers(DragOperation::Copy)`,
  attached with `.drop_feedback(|_, _| …)`. Hyprland still reports Move, but the offer is
  delivered, and Dolphin leaves the source file in place; importing reads the file and writes a
  copy regardless. Verified with `WAYLAND_DEBUG=1` (`set_actions(3,1)` then `drop`/`finish`)
  and a real Dolphin drag. `Tx::finish_drop`/`DropFeedback::ask` exist for Ask drops but Ask
  needs the source to offer the Ask action (Dolphin offers Copy|Move only).
- Import is drag-and-drop only.
- There is no `checkbox` element: use `el().role("checkbox").label(..).checked(bool)
  .focusable(true).on_press(|s| s.flag = !s.flag)` and draw the box yourself. `ElementInfo`
  has no `checked` field, so assert the app flag, not the tree. The check mark is a
  `canvas_with` polyline (`import::check_points`) in `background` over the `accent` box, keyed
  `import-compress-check` and built only while checked.
- One grid for every screen: `grid::view` shows `AppState::visible_items()`, which is the import
  queue (`import_items`, `GifResult`s with the path as id and the file's size) in `Mode::Import`.
  While importing, `selected` is the queue's selection; `open_import` parks the results selection
  in `import_return_selected` and `leave_import` restores it. The import viewport is keyed
  `grid::viewport_key(Mode::Import)` (`import-grid`, content `import-grid-cells`) so Rune never
  carries the results grid's scroll into it; the scroll fields (`scroll_y`, `grid_viewport_h`)
  are shared, since only one grid is on screen.
- A bar that fills a fraction of a flexible track: two children with `.grow(fraction)` and
  `.grow(1.0 - fraction)` (flex basis 0 splits the width in that ratio). Its presented width
  springs, so a test snaps with `tx.instant()` before reading it.

## Escape and quitting (verified)

- Escape while a text field is focused must be handled with `.on_input_key(|s, ev, tx| …)`;
  a focused field keeps Escape, Enter and plain keys from the root `on_key`. Ctrl chords it does
  not edit with **do** reach the root `on_key`, so grid-only bindings (delete, rename, import)
  return early while `state.query.focused` (verified by `delete_does_not_fire_while_the_search_field_has_focus`).
- Escape on the grid: handle it in the root/app `on_key` (before movement matching), set a
  test-visible `quit_requested` flag, then `tx.quit()`.
- `Tx::quit()` is process-global; asserting a state flag is the practical Runtime test.

## Search, focus and pagination (verified)

- Programmatic focus: `tx.focus("key", false)`; the target must be `.focusable(true)` — a
  scroll viewport works. `rt.presented_focus_key()` confirms it. `.autofocus()` alone did
  **not** focus a `text_input` in the headless Runtime; apply initial focus from `poll`
  (`tx.focus("search", false)` once). A "focus search" binding handled in the root `on_key`
  calls `tx.focus("search", true)`; plain keys typed in the focused field stay text and never
  reach the root `on_key`.
- **A field's model focus beats `tx.focus` in the same change.** Rune's focus pass takes a
  field whose `TextEdit::focused` is true ("newly requested") over a `Tx::focus` request, and
  when nothing else wins it keeps any model-focused field focused. Clearing the claim
  (`state.query.focused = false`) before the `tx.focus` call is what actually moves focus away.
  This is why launch focus must clear the search field even though `poll` asks for the cell.
- `Tx::select_all_text` selects `El::selectable` text, **not** a `text_input`. To focus the
  field with its query selected (the `focus_search` binding), set the model selection:
  `state.query.set_selection(0, state.query.text.len())`, then `tx.focus("search", true)`.
  Typing over the selection replaces it; a test can assert `(anchor, focus) == (0, len)`.
- A loading state that must be observable cannot be produced by calling the source inside
  a key handler (Enter no longer searches; typing arms a debounce in `poll` that fires on
  its timer): use a queued request plus a one-frame cooldown that `poll` decrements, then
  execute; the status paints for a frame.
- Pagination trigger: `.on_visible(|s, visible, tx| { if visible { s.request_next_page() } })`
  on the **last** cell only. New pages append new cells, so the new last cell triggers again
  while `has_next` is true.
- Stale responses: `apply_page(state, generation, page, result, now, tx)` bails unless
  `generation == state.generation`; expose it so tests can inject an old generation.
- Status messages stay up by setting `status_until = f64::INFINITY` while a request is
  pending; `poll` clears them when finished or when the timeout passes.

## Copy keys on the grid (verified, phase 2)

- A focused scroll viewport (`.key("grid")`) does **not** deliver `Return` to the root `on_key`;
  Rune's focused row/scroll Return activation wins. Put `.on_key(crate::app::on_key)` on the
  **cell** element (role `option`, `focusable`) and move focus to the first cell after a page
  lands (`tx.focus(grid::cell_key(item), false)`), not to the viewport. `presented_focus_key()`
  then reports `cell-<id>` (or `cell-<id>-<ext>` for library variants).
- `.on_key_preview`/root preview was not enough to beat the row activation; the cell handler is
  the reliable route. Keep the root `col().on_key(on_key)` as the unfocused/fallback path.
- A focused text field still owns `Enter` (`on_submit`): here it defocuses to the grid and
  never searches (a pending debounced search still fires on its timer).

## Cursors and pointer affordance (verified)

- Pressable elements do **not** get a pointing hand by default. Set
  `.cursor(Cursor::Pointer)` explicitly on each one (buttons, links, grid cells) — verified
  with `rune::Cursor`.
- Alternative blanket default: `cx.press_cursor(Cursor::Pointer)` inside the view; it applies
  to every element with `on_press`/`on_double_press` but not to a bare `role("link")`.
- Test hover with `rt.pointer_move(x, y)` then `rt.cursor()`; `Cursor` is re-exported at the
  crate root.

## Shell layout and key routing (verified)

- Grid: build explicit rows using the same column count as keyboard navigation. Flex wrapping can
  put a fractional-width cell on the wrong row. Compute each square from the measured width
  with `grid::side(state.grid_width, state.config.grid_min_side)`. The first view uses the
  default `grid_width` until the grid’s `.on_layout` measures the real width.
- Per-side padding exists: `.px`, `.py`, `.pt`, `.pb`, `.pl` (and `.ml`/`.mr`). A `text_input`
  draws no fill or border of its own; `ElementInfo.inset` (padding + border, `[l, t, r, b]`) is
  where its text starts, so `rect[0] + inset[0]` is the text inset a test can assert.
- Headless resize: `rt.set_viewport((w, h), scale)`, then `rt.update(|_, tx| tx.instant())` and
  a few frames so `grid_width` and the springs settle.
- Selection keys: put `.on_key(app::on_key)` on the root `col()`; Rune **skips descendant
  `on_key` while a text field has focus**, so typing `h`/`j`/`k`/`l` never moves the grid.
  For the no-focus case set `AppSpec.on_key` / `Runtime.on_key` too. Handlers run only for
  focused elements otherwise.
- Per-frame upkeep (status timeout, clamp selection after a filter): `AppSpec.poll` /
  `Runtime.poll = Some(fn(&mut S, f64, &mut Tx) -> bool)`; return `true` only when state
  changed. The `f64` is the frame clock in seconds.
- Footer hints are `footer::hints(keybinds, footer::Screen)`; each key is bracketed
  (`[Ctrl+D]`) followed by a lowercase description. A status replaces the same single
  `footer-hints` text element, then reverts when `now >= status_until`. Paint the brackets in
  accent by giving that one muted text element
  `.spans(vec![Span::new(start, end).color(accent)])`; `Span` offsets are UTF-8 **bytes**, so
  scan `char_indices` for `[`/`]` (macOS key symbols are multi-byte). `ElementInfo` has no span
  colours, so a Runtime test can assert only the base `text_color`; check the accent in a
  `--snap` (both colours show in the footer band).
- Rune clamps the scroll offset itself when the same grid key is rebuilt with shorter content.
  Measured in phase 4: after a filter shrinks the grid, `scroll_y` lands on the last valid row a
  frame or two after the new layout. Do not add an app-side clamp (it measured redundant); tests
  must advance a few frames before asserting the offset.
- Tests set `runtime.on_key = Some(app::on_key); runtime.poll = Some(app::poll);` before
  `frame`, and click a cell to focus it before sending movement keys.

## Startup and app arguments (verified)

- Rune populates `rune::displays()` before invoking app init on desktop and in headless scripts.
  Display sizes are in physical pixels. Divide by the display scale for logical dimensions.

- Rune's headless CLI flags (`--snap`, `--tree`, `--scene`, …) arrive in `std::env::args`.
  Use `rune::extra_args()` for the app's own words: it parses and strips tooling flags.
  `rune::is_headless()` answers the same question. `--version` is handled in `main` before
  `rune::run`, so it never triggers config or requirement checks.
- `AppSpec::scenes` run **after** `init`, so a scene can override a booted modal:
  `("home", |s| s.mode = Mode::Home)`; then `--scene home --snap`.
- `Tx::quit()` quits the app from a handler; `Tx::open_url(&url)` opens the browser (returns
  `Result`, which a modal's Link action ignores on failure).
- With no Vulkan driver, `--snap` still works headlessly (CPU fallback) but logs `radv`
  warnings; ignore them.

## Modals (verified)

- Anchor the shortcut card above its footer hint with `anchored_fit` and mount it without
  `ui::modal::layer` so it has no backdrop. Put `modal_tx` on the card for focus trapping and
  dismissal. Keep the list scrollable.

- Use the shared `ui::modal` card, layer, fields, and buttons for multi-field forms. Keep each field's
  `TextEdit` in the draft and bind it with `.on_edit`.
- `Tx::open_folder` requires Rune's `native-file-dialog` feature. Read the folder from its
  answer callback. The callback runs after the sheet returns, so check that the draft still exists.

- Blocking + escape policy lives on the overlay root: `.modal_trap()` makes everything behind
  inert (pointer, hover, keyboard, a11y) and ignores Escape; `.modal(click_outside, dismiss)`
  does the same but Escape / outside click invoke `dismiss`. There is no need for a manual
  backdrop press handler.
- Overlay shape that works: a `col().key("modal-layer").absolute(0.0, 0.0).w_full().h_full().center()`
  with an absolutely positioned full-size backdrop child, then the card child. Card
  `.w(560.0).max_h(680.0)`; put long text in a bounded `.max_h(360.0).scroll(..)` column and
  call `.wrap()` on the text so buttons stay inside the frame.
- `.autofocus()` on the input (or primary button) pulls focus into the modal; otherwise an
  app-level key handler can still see keys.
- Text field submit: `.on_submit(|s: &mut S, _tx| { let value = edit(s).text.clone(); … })`.
- `Modal::dismissable()` lets Escape/outside click send `ModalAction::Dismiss`; there is no second
  button (the rename modal). The API-key and error modals are never dismissable.
- A modal over a screen (rename over home) is a child of that screen's root; `modal_trap`/`modal`
  makes the screen inert. The root `on_key` still returns early while `state.modal` is set,
  because the next point lets chords through.
- **A focused text field passes chords it does not edit with (e.g. `Ctrl+R`, `Ctrl+D`) on to the
  app-level `on_key`** (`Runtime.on_key` / `AppSpec.on_key`): letters and Enter stay in the
  field, but a Ctrl chord does not. A binding that must not fire while typing checks the field's
  model (`state.query.focused`) itself.
- Clippy `-D warnings` rejects `Rc<dyn Fn(&mut S, ModalAction)>` fields as `type_complexity`;
  give it a `type ActionHandler<S> = Rc<dyn Fn(…)>` alias.

## Runtime state in tests

`rt.frame(dt)` re-runs the view **only when state changed through a handler or `rt.update`**.
Mutating `rt.state` directly and calling `frame` does not commit. Use:

```rust
rt.update(|s, _tx| s.modal = Some(Modal::new("Hi", "There")));
rt.frame(0.0);
```

This was the cause of "modal elements do not exist" when seeding a test state.

## Practical gotchas

- Pin one `rev` everywhere. Mixed revs build two copies of Rune or silently skip patches
  (`Patch ... was not used in the crate graph`).
- `.key(..)` strings are app-scoped; component-internal keys can collide.
- `poll` must return `true` only when visible state changed; do no work at rest.
- Defer disk/network/indexing startup to `App::on_ready`, not `main` or `view`.
- Rune is pre-release and `dev` moves; if an API differs from this file, trust the
  pinned `rev`'s source and examples, then update this skill.

Settings and Import share a checkbox with a `muted` outline so it stays visible against a surface.
Klipy search and thumbnail workers wake Rune after sending their results to `poll`.
