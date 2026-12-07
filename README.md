# gif-search

A keyboard-driven desktop app for Windows, macOS and Linux: search [Klipy](https://klipy.com) for GIFs,
copy one to the clipboard, and keep the ones you copied in a local library.

## Requirements

- [Rust](https://rustup.rs) (edition 2024) and [just](https://github.com/casey/just)
- On Windows with the MSVC Rust toolchain, Visual Studio Build Tools with Desktop development with C++
- ImageMagick (`magick` on `PATH`; on macOS the Homebrew and MacPorts locations are found too)
- A clipboard tool: `wl-copy` (`wl-clipboard`) on Wayland, `xclip` or `xsel` on X11; built-in clipboard support on Windows and macOS
- A free Klipy API key from <https://partner.klipy.com/api-keys>

## Install

```sh
just install
```

This installs `~/.local/bin/gif` (make sure it is on your `PATH`) plus a desktop entry on Linux
or `~/Applications/gif-search.app` on macOS. On Windows it installs
`%LOCALAPPDATA%\Programs\gif-search\gif.exe`. Add that directory to your user `PATH`
to run `gif` from any terminal. `just uninstall` removes the installed command and any
desktop entry or app bundle created by the install.

Run `gif`, or `gif cats` to search straight away. On first launch the app asks for your API key
and saves it to the config; setting `KLIPY_API_KEY` in the environment works too and wins.
On Windows, use `gif --version | Out-Host` in PowerShell to read the version from the GUI executable.

## Configuration

Press **Ctrl+,** in the app to open [Settings](docs/spec.md#configuration).

The config lives at `~/.config/gif-search/config.toml` (`%APPDATA%\gif-search\config.toml` on Windows) and is created with every default on
first run. Manual config edits apply on the next launch.

```toml
library_path = "~/Seafile/Pictures/gifs"   # optional

[keybinds]
copy = ["enter", "y"]
```

- **Keybindings:** every action, its default and the combo syntax are in
  [`docs/keybinds.md`](docs/keybinds.md).
- **Library:** copied and imported GIFs are saved in `~/.local/state/gif-search`
  (`$XDG_STATE_HOME/gif-search`), or in `%LOCALAPPDATA%\gif-search\library` on Windows. Set `library_path` to an absolute path, or one starting with
  `~` or `$HOME`, to use another folder. Existing files are not moved.
- **Everything else** (colours, `per_page`, the full default file):
  [`docs/spec.md`](docs/spec.md#configuration).

## Contributing

```sh
just setup   # fetch dependencies, enable the pre-commit hook (lint + tests)
just build   # build release executables
just run     # run the development build
just test
just lint
```

`just` lists every recipe. Read [`AGENTS.md`](AGENTS.md) for the working rules and
[`docs/spec.md`](docs/spec.md) for how the app must behave.
