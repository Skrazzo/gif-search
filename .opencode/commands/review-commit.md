---
description: Review a commit: mutation-test its tests, review the tests and spec, then a targeted code pass
---

Review commit `$ARGUMENTS` (use `HEAD` if empty). This is a read-only review: report
findings, change nothing in the user's working tree, and do not commit.

Assume every test is weak until you have evidence that it fails when the behaviour it names
breaks. A test name, a comment, or a skill rule claiming coverage is not evidence.

## 0. Setup

1. Read `AGENTS.md`, `docs/spec.md`, and the `testing` skill (load it with the `skill` tool).
2. `git show --stat <sha>` and `git show <sha>` to see the change.
3. Create a throwaway worktree at the commit, outside the repo:
   `git worktree add --detach "$(mktemp -d)/review" <sha>`. Run every build, test and
   mutation there. The user's tree may hold uncommitted work: never edit, stash or reset it.

## 1. Mutation testing (evidence first)

In the worktree:

```sh
git diff <sha>^ <sha> -- src > /tmp/review.diff
cargo mutants --in-diff /tmp/review.diff
```

(cargo-mutants 27 does not accept `-` for stdin on `--in-diff`.)

- If `cargo mutants` is not installed, say so in the report, do not install it, and do
  step 1b only.
- Read `mutants.out/missed.txt`. For each missed mutant, decide whether it is a **gap** (a
  test should fail) or **equivalent** (no observable behaviour changes, e.g. a log call).
  Justify each equivalent mutant in one line.

### 1b. Hand mutations

`cargo mutants` replaces whole function bodies and swaps operators. It does **not** delete
individual statements. For every statement in the diff that protects data or state, delete
or disable it yourself, one at a time, rerun the relevant `cargo test --test <name>`, and
record the result. Restore the file between runs, and check `git diff` to confirm each
mutation really applied. Target these statements:

- cleanup and rollback (removing temp files, undoing in-memory state after a failed write)
- persistence calls (`save`, `flush`, `rename`)
- guards and existence checks (`if exists`, `if let Some`, early returns)
- one condition in a compound filter (`a && b` → `a`)
- sanitising/validation branches (let the unsafe input through)
- constants the spec fixes (versions, limits)

A mutant caught only by an unrelated test counts as **missed** for the test that claims to
cover it.

## 2. Test and spec review

For each test touched by the commit:

- **Name vs assertions.** Does it assert the outcome its name promises?
- **Setup creates the condition.** Do inputs that should collide really collide? Does an
  injected failure happen *after* the side effect it should clean up? Prove it by running
  the code or asserting the precondition.
- **Assertion strength.** Flag `contains`, `is_ok`, `is_some` and `len() > 0` where the
  exact value is known.
- **Persistence.** Is the claim verified by reloading from disk (reopening), or only by
  reading the object that did the write?
- **Precision.** Does a "only this one changes" test include a near-miss neighbour that
  must stay unchanged (same id, other variant)?
- **Boundaries.** For sanitisers and paths: absolute paths, `..`, `.`, empty, separators,
  unicode, Windows separators.

Then map coverage the other way:

- Every public function, branch and error path added by the commit: covered, weakly
  covered, or untested.
- Every spec line in `docs/spec.md` the commit touches: is there a test that fails if it
  breaks?
- Skill or doc text the commit adds: is each factual claim true? Run it. A wrong rule
  in a skill gets copied by the next agent.

## 3. Targeted code review

Do not read line by line for style. Check only:

- **Trust boundaries:** paths, filenames, remote ids, external input, process arguments.
- **Data loss:** overwrites, partial writes, crash mid-write, rollback on every error path.
- **Behaviour outside the spec:** what happens on input or failure the spec never mentions.
- **Resource and platform:** leaked handles/temp files, blocking work on the UI thread,
  Linux/macOS/Windows path differences.
- **Unneeded complexity:** code, options or abstractions nothing uses.

## 3b. Necessity and duplication

List every name the commit adds: functions, types, helpers, recipes, commands, config keys,
files, doc sections. For each one, answer:

1. What does it do that nothing already in the repo does? Search for it (`grep`, `just
   --list`, existing modules) before answering.
2. Who calls it, and was it part of the task? A new entry point nobody asked for is a
   finding even if it works.

Flag these, with the fix (usually deletion):

- **Forwarders and aliases:** a function, recipe or command whose body only calls another
  one, or only combines things callers can already run, e.g. a `check` recipe that runs
  `lint` then `test` when the hook can call `just lint && just test` directly.
- **Indirection added instead of the asked change:** the task said to change X, and the
  commit added Y for X to call.
- **Single-use abstractions**, options nothing sets, code kept "for later".
- **Copied code:** blocks repeated in the diff or already present elsewhere. Name the
  original it should reuse.
- **Copied facts:** the same default, command or rule written in two docs.

## 3c. Documentation

Use the "Where things are documented" table in `AGENTS.md`.

- Everything new that a user or agent must know (recipe, config key, flag, convention,
  gotcha found while working) is documented once, in its home, in this commit. Missing is
  a finding.
- Anything documented in a second place is a finding: keep the home and link to it.
- For every name the commit renames or removes, grep the repo for the old name. Every
  stale mention is a finding.

## 4. Report

Remove the worktree (`git worktree remove --force <path>`), then reply with:

1. **Mutation table:** mutation → suite result → test that should have caught it. Tool
   mutants and hand mutants in one table.
2. **Findings**, most severe first. Severity order: data loss/corruption, security
   boundary, spec requirement untested, test name promises more than it checks, everything
   else. Each finding: file:line, what is missed, a concrete failing scenario, and the
   smallest fix (the exact input or assertion to change).
3. **Wrong rules** in skills or docs, with the correct rule.
4. **Not checked:** one line naming what you skipped.

Only report findings you verified by running code or reading the exact code path. If a test
is solid, say so in one line. No padding.
