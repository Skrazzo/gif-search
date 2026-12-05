---
name: Just
description: Use whenever adding, changing, or running project tasks (lint, test, build, install) in this repository. Covers the justfile recipe conventions and how to list and run commands.
---

# Just

Tasks run through [`just`](https://github.com/casey/just), not ad-hoc shell scripts or
npm scripts. The recipe runner is the single entry point for every project command.

## Running commands

```sh
just            # same as `just --list` (the default recipe is hidden)
just --list     # list every available recipe
just lint       # run one by name
```

Bare `just` must only list recipes. Keep the default recipe hidden and delegating to
`just --list`:

```just
# List available recipes
_default:
    @just --list
```

## Adding a recipe

- Add a short `# comment` above each recipe — that comment is the description shown by
  `just --list`, so it must say what the command does.
- One recipe per task. Recipes must exit non-zero on failure; no `|| true` and no
  interactive prompts (hooks and agents call them).
- Platform-specific steps use one `#!/usr/bin/env bash` shebang block with `set -euo pipefail`
  and `if [ "$(uname -s)" = "Darwin" ]` (see `install`); `just` still interpolates `{{variables}}` inside it.
- Recipes are documented in `docs/spec.md`; add or update the entry there.
- Keep the actual command in the recipe, not duplicated in git hooks or scripts. Hooks
  call `just <task>`.
