# gif-search

A keyboard-driven desktop app for Linux and macOS: search [Klipy](https://klipy.com) for GIFs,
copy one to the clipboard, and keep the ones you copied in a local library.

## Requirements

- [Rust](https://rustup.rs) (edition 2024) and [just](https://github.com/casey/just)
- ImageMagick (`magick` on `PATH`; on macOS the Homebrew and MacPorts locations are found too)
- A clipboard tool: `wl-copy` (`wl-clipboard`) on Wayland, `xclip` or `xsel` on X11; nothing on macOS
- A free Klipy API key from <https://partner.klipy.com/api-keys>

## Install

```sh
just install
```

This installs `~/.local/bin/gif` (make sure it is on your `PATH`) plus a desktop entry on Linux
or `~/Applications/gif-search.app` on macOS. `just uninstall` removes them.

Run `gif`, or `gif cats` to search straight away. On first launch the app asks for your API key
and saves it to the config; setting `KLIPY_API_KEY` in the environment works too and wins.

## Configuration

Press **Ctrl+,** in the app to open [Settings](docs/spec.md#configuration).

The config lives at `~/.config/gif-search/config.toml` and is created with every default on
first run. Manual config edits apply on the next launch.

```toml
library_path = "~/Seafile/Pictures/gifs"   # optional

[keybinds]
copy = ["enter", "y"]
```

- **Keybindings:** every action, its default and the combo syntax are in
  [`docs/keybinds.md`](docs/keybinds.md).
- **Library:** copied and imported GIFs are saved in `~/.local/state/gif-search`
  (`$XDG_STATE_HOME/gif-search`). Set `library_path` to an absolute path, or one starting with
  `~` or `$HOME`, to use another folder. Existing files are not moved.
- **Everything else** (colours, `per_page`, the full default file):
  [`docs/spec.md`](docs/spec.md#configuration).

## Contributing

```sh
just setup   # fetch dependencies, enable the pre-commit hook (lint + tests)
just run     # run the development build
just test
just lint
```

`just` lists every recipe. Read [`AGENTS.md`](AGENTS.md) for the working rules and
[`docs/spec.md`](docs/spec.md) for how the app must behave.
