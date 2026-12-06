# gif-search

A keyboard-driven desktop app for finding GIFs and copying them. Search is provided by
[Klipy](https://klipy.com) only.

## Requirements

- **ImageMagick** — the `magick` command must be on `PATH`. On macOS the app also checks
  `/opt/homebrew/bin`, `/usr/local/bin` and `/opt/local/bin`, so the installed bundle finds and
  runs it when launched from Finder.
- **A clipboard tool**:
  - Wayland: `wl-copy` (package `wl-clipboard`);
  - X11: `xclip` or `xsel`;
  - macOS: the built-in pasteboard, nothing to install.

## Install

```sh
just install
```

This builds a release binary and installs it as `~/.local/bin/gif`. On Linux it also writes
`~/.local/share/applications/gif.desktop`; on macOS it installs `~/Applications/gif-search.app`
(a `Contents/MacOS/gif` executable plus `Contents/Info.plist`) instead, so Spotlight and
Launchpad find it. Make sure `~/.local/bin` is on your `PATH`.
`just uninstall` removes the command, the desktop entry and the bundle, and is safe to run when
they are absent.

## API key

Klipy needs a free API key: create one at <https://partner.klipy.com/api-keys>.

- Set `KLIPY_API_KEY` in the environment, or
- let the app ask on first launch and save the key into the config file.

The environment variable wins over the file and is never written back.

## Configuration

`~/.config/gif-search/config.toml` is created with every default on first run. Missing keys
are filled in and written back; comments and unknown keys are preserved. The file is read
once at startup, so edits require a restart.

Colours are `#rrggbb` only. Every configurable binding, its accepted syntax and its default
is documented in [`docs/keybinds.md`](docs/keybinds.md); footer hints are rendered from the
configured bindings.

## Library

Copied GIFs and first-frame WebP images are saved in the library:

- default: `$XDG_STATE_HOME/gif-search` (`~/.local/state/gif-search`);
- override with `library_path = "/absolute/path"` in the config. `~` and `$HOME` prefixes are
  accepted; relative paths are rejected. The directory is created on first use and holds the
  media files plus `manifest.json`.

Changing `library_path` never moves or deletes existing media: the new directory starts empty
and the old one is left untouched. A synced folder such as
`library_path = "~/Seafile/Pictures/gifs"` works the same way. Copy-once files live in the
system temporary directory (`<tmp>/gif-search`) so pasted file references survive the app.

The config does not seed `library_path`; when the key is absent the default location is used.

## Usage

```sh
gif                 # home screen (the library)
gif cats and dogs   # start a Klipy search immediately
gif --version       # print the version and exit
```

The grid has focus at launch. Use the configured movement keys to move the selection; press the
search key (`/`) to focus the search box and filter the library, then `Enter` to search Klipy.
Results paginate as you reach the bottom, and `Esc` in the search box returns to the grid. See
[`docs/keybinds.md`](docs/keybinds.md).

`Ctrl+I` replaces the grid with the import screen: drag GIF, WebP, PNG or JPEG files onto the drop
zone (import is drag-and-drop only), leave **Compress GIFs** on to shrink GIFs over 500 KiB, then press
**Import**. Originals are never modified; PNG/JPEG files are converted to WebP at native size.
`Esc` cancels without importing.

`Ctrl+D` on a library item arms deletion for two seconds (danger border and a footer hint); press it
again to delete that one variant. Any other key cancels.

`Ctrl+R` on a library item opens a dialog holding its name: type a new one and press `Enter` (or
**Save**) to rename the item and its file, or `Esc` to cancel.

On a result (or a library item), `Enter` copies the GIF, `Ctrl+Enter` copies it without saving
to the library, `Shift+Enter` copies an image of its first frame as lossy WebP, and
`Ctrl+Shift+Enter` copies that image without saving. A successful copy closes the window.
The footer shows the current status (`Copying GIF…`, `GIF copied`, `Creating image…`, …).

## Development

| Command | What it does |
| --- | --- |
| `just` | list recipes |
| `just run` | build and run the development app |
| `just test` | `cargo test` (no network, no display server required) |
| `just lint` | `cargo fmt --check`, `cargo clippy -- -D warnings`, colour linter |
| `just setup` | enable the git pre-commit hook |
| `just install` | release build + `gif` command + desktop entry (app bundle on macOS) |
| `just uninstall` | remove the command, desktop entry and macOS app bundle |

The project is Rust 2024. Rune is pinned to a `dev` revision in `Cargo.toml`; the `rune`
skill documents the matching `[patch.crates-io]` block, which must stay on the same revision.
