# AGENTS.md

Project guidance for coding agents.

## Read first

| File | Read when |
| --- | --- |
| [`docs/spec.md`](docs/spec.md) | Before any feature work. It defines what gets ported, adjusted, or upgraded in the Rust rewrite. |
| [`docs/phase-1-todo.md`](docs/phase-1-todo.md) | Before starting phase 1. It is the ordered work order: tasks, tests to write first, and the definition of done. |
| [`.opencode/skills/rune/SKILL.md`](.opencode/skills/rune/SKILL.md) | Before writing or changing UI. Load it with the `skill` tool (`rune`). Rune is an uncommon framework — do not guess its API. |
| [`.opencode/skills/testing/SKILL.md`](.opencode/skills/testing/SKILL.md) | Before writing or running tests. Load it with the `skill` tool (`testing`). |

Working rules: TDD (failing test first), one phase-1 task per commit, and update the `rune`
and `testing` skills with anything you had to discover — the next agent inherits them.

The original Python app in the main `gif-search` worktree is the behavioural reference;
`docs/spec.md` wins when the two disagree.
