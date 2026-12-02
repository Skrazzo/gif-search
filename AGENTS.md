# AGENTS.md

Project guidance for coding agents.

## Read first

| File | Read when |
| --- | --- |
| [`docs/spec.md`](docs/spec.md) | Before any feature work. It defines what gets ported, adjusted, or upgraded in the Rust rewrite. |
| [`.opencode/skills/rune/SKILL.md`](.opencode/skills/rune/SKILL.md) | Before writing or changing UI. Load it with the `skill` tool (`rune`). Rune is an uncommon framework — do not guess its API. |
| [`.opencode/skills/testing/SKILL.md`](.opencode/skills/testing/SKILL.md) | Before writing or running tests. Load it with the `skill` tool (`testing`). |

The original Python app in the main `gif-search` worktree is the behavioural reference;
`docs/spec.md` wins when the two disagree.
