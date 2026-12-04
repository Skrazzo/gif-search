# AGENTS.md

Project guidance for coding agents.

## Read first

| File | Read when |
| --- | --- |
| [`docs/spec.md`](docs/spec.md) | Before any feature work. It defines what gets ported, adjusted, or upgraded in the Rust rewrite. |
| [`.opencode/skills/rune/SKILL.md`](.opencode/skills/rune/SKILL.md) | Before writing or changing UI. Load it with the `skill` tool (`rune`). Rune is an uncommon framework — do not guess its API. |
| [`.opencode/skills/testing/SKILL.md`](.opencode/skills/testing/SKILL.md) | Before writing or running tests. Load it with the `skill` tool (`testing`). |

Working rules: TDD (failing test first), one task per commit, and the pre-commit hook
runs `just lint && just test`. Update the `rune` and `testing` skills with new or changed
rules — the next agent inherits them.

## Add nothing that already exists

Every new name (function, type, helper, recipe, command, config key, file, doc section) must
do something no existing one does. Before adding one, search for what already covers it.

- Change the thing you were asked to change. "Run the tests in the pre-commit hook" means
  editing the hook, not adding a recipe for it to call.
- No forwarders or aliases: a function, recipe or command that only calls another one, or
  combines two that callers can already run (`check: lint test`), is not added.
- No abstraction with one caller, no option nobody sets, nothing "for later".
- Copying a block of code or a fact? Use the original or move it to one shared place.

## Where things are documented

Each fact has exactly one home. Other places link to it; they don't restate it.

| Fact | Home |
| --- | --- |
| Product behaviour, settings, defaults | `docs/spec.md` |
| User setup and install | `README.md` |
| What a recipe does | its comment in `justfile` |
| Recipe conventions | `just` skill |
| Test conventions and gotchas | `testing` skill |
| UI and Rune conventions | `rune` skill |
| Agent working rules | this file |

A change that adds or changes something a user or agent must know (a recipe, config key,
flag, convention, or gotcha found while working) updates its home in the same commit. A
change that renames or removes something greps for it and fixes every stale mention.

Git hygiene: read `git status` and `git diff` before staging, and stage explicit paths.
`git add -A` only when every change is yours — a dirty tree may hold the user's work.

The original Python app in the main `gif-search` worktree is the behavioural reference;
`docs/spec.md` wins when the two disagree.
