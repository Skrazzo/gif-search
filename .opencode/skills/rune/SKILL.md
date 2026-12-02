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

When the local examples are more useful than the remote docs, clone the repo and read
`examples/hello` (smallest app), `examples/settings` (full window, menus), and
`examples/kit-gallery` (every component). Prefer copying patterns from examples over
inventing API.

## Depending on Rune

Copy the pin below into the workspace root. Cargo does **not** inherit
`[patch.crates-io]` from a dependency, so every patch entry must repeat the exact same
`rev` as the `rune` dependency. When bumping, re-read Rune's root `Cargo.toml` at the new
`rev` and copy its full patch list.

```toml
[dependencies]
rune = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }

[patch.crates-io]
winit = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
sctk-adwaita = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
parley_engine = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
wgpu-hal = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
naga = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
accesskit_windows = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
accesskit_macos = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
accesskit_atspi_common = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
accesskit_unix = { git = "https://github.com/anomalyco/rune", rev = "f80b6982dee46f375e208f601c5f97de2000d3cb" }
```

Keep `winit`/`sctk-adwaita` and `accesskit_atspi_common`/`accesskit_unix` patched together.

- **Linux build packages:** `libxkbcommon`, `libwayland-client` (Arch: `pacman -S libxkbcommon wayland`).
  Wayland-only apps can set `default-features = false` on `rune` to drop X11 linkage.
- **macOS:** call `rune::prewarm_gpu()` first in `main` to prewarm shaders.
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
- If you need a GPL-free set of ready-made controls, add `rune-kit` (buttons, inputs,
  markdown, virtual lists). Its `Kit`/`Button` components are themable.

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

## Motion

- Springs: `.motion(motion::SNAPPY)` or `Spring::new(duration, bounce)`. Retargeting
  preserves position and velocity.
- `Tx::instant()` snaps a state change with no animation; use it for startup state.
- Respect Reduce Motion: it is handled by the framework (spatial travel becomes a fade),
  so prefer spring/transition APIs over hand-rolled timers.

## Verifying UI work (do this before claiming done)

Debug builds expose a headless CLI on the built binary:

```sh
cargo build
B=target/debug/gif-search
$B --list-scenes
$B --snap /tmp/ui.png --size 1040x720 --settle          # render to PNG
$B --tree /tmp/tree.json --settle                       # element/layout/a11y tree
$B --script script.json --frames 24 --every 3 --strip /tmp/strip.png
```

Then actually look at the PNG (open the file) and inspect the tree for the elements you
expect. `--tree` also includes the accessibility tree, so it catches missing `.label`/
`.role`, focus issues, and zero-size layout (a common flex/scroll bug).

Headless integration tests need no display server:

```rust
use rune::{Env, Runtime};

let mut rt = Runtime::new(State::default(), view, (1040.0, 720.0),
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

## Practical gotchas

- Pin one `rev` everywhere. Mixed revs build two copies of Rune or silently skip patches
  (`Patch ... was not used in the crate graph`).
- `.key(..)` strings are app-scoped; component-internal keys can collide.
- `poll` must return `true` only when visible state changed; do no work at rest.
- Defer disk/network/indexing startup to `App::on_ready`, not `main` or `view`.
- Rune is pre-release and `dev` moves; if an API differs from this file, trust the
  pinned `rev`'s source and examples, then update this skill.
