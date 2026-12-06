# Keybindings

Every keybinding lives in the `[keybinds]` table of `~/.config/gif-search/config.toml`.
Each action takes one combo string or an array of combo strings.

## Syntax

- **Modifiers:** `ctrl`, `cmd`, `shift`, `alt`, joined to the key with `+`.
- **Keys:** `enter`, `esc`, `left`, `right`, `up`, `down`, or a single character such as `h`
  or `/`.
- Matching is exact: `ctrl+h` does not match a bare `h` or `ctrl+shift+h`. Off macOS, either
  Ctrl or Cmd satisfies a `ctrl` binding; a binding written with `cmd` only matches on macOS.
- An invalid binding, an unknown action name, modifier or key, or the same combo bound to two actions is a
  startup error naming the problem; the app does not silently ignore it.

## Actions

| Config key | Default | What it does |
| --- | --- | --- |
| `move_left` | `["h", "left"]` | Move the selection one cell left. |
| `move_right` | `["l", "right"]` | Move the selection one cell right. |
| `move_up` | `["k", "up"]` | Move the selection one row up. |
| `move_down` | `["j", "down"]` | Move the selection one row down. |
| `copy` | `"enter"` | Copy the selected GIF. |
| `copy_once` | `"ctrl+enter"` | Copy the selected GIF once. |
| `copy_image` | `"shift+enter"` | Copy the selected GIF as an image. |
| `copy_image_once` | `"ctrl+shift+enter"` | Copy the selected GIF as an image once. |
| `delete` | `"ctrl+d"` | Delete the selected GIF from the library; on the import screen, remove the selected file from the list (one press, nothing on disk). |
| `rename` | `"ctrl+r"` | Rename the selected library item (its title and file); home screen only. |
| `import` | `"ctrl+i"` | Import GIFs or pictures into the library. |
| `focus_search` | `"/"` | Focus the search field from the grid. |
| `quit` | `"esc"` | Quit when the grid has focus; go back from Klipy results or the import screen. |

The search field always leaves focus on the Escape key itself, whatever `quit` is bound to: a
text field keeps printable keys for typing, so it cannot hand them to an action.

Defaults stay `ctrl`-based on every platform. Footer hints are rendered from whatever is
configured here, translated to the platform's symbols (`⌃⇧↵` on macOS,
`Ctrl+Shift+Enter` on Linux). The footer shows only the bindings that apply on the current
screen, each key in brackets: home lists delete, rename and import, Klipy results hide them and show
`quit` as "back", and the import screen shows move, `delete` as "remove" and `quit` as "back".

## Example

Override two actions; everything else keeps its default:

```toml
[keybinds]
copy = ["enter", "y"]
quit = "q"
```
