---
name: Testing
description: Use when writing, changing, or running tests in this project. Placeholder — conventions and commands are not defined yet.
---

# Testing

TODO: document test layout, how to run tests, and what to cover.

Intended conventions (fill in as the Rust port takes shape):

- Unit tests live beside the code (`#[cfg(test)]`); integration tests live in `tests/`.
- UI behaviour is tested headlessly with Rune's `Runtime` (see the `rune` skill).
- `cargo test` is the entry point; add `cargo clippy --all-targets -- -D warnings`.
