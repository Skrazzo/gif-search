# gif-search project tasks. Bare `just` lists them.
#
# Recipes are non-interactive and exit non-zero on failure: hooks and agents call them.

home := env_var_or_default("HOME", "/tmp")
bin := home / ".local" / "bin"

# List available recipes
[private]
default:
    @just --list

# Build and run the development app
run:
    cargo run

# Run the test suite
test:
    cargo test

# Check formatting, lints and the colour rule (non-interactive, no auto-fix)
lint:
    cargo fmt --check
    cargo clippy -- -D warnings
    cargo test --test no_hardcoded_colors

# One-time local setup: fetch dependencies and enable the git hooks
setup:
    cargo fetch
    chmod +x .githooks/pre-commit
    git config core.hooksPath .githooks

# Release build, install the `gif` command and the desktop entry
install:
    cargo build --release
    install -d "{{bin}}"
    install -m 755 target/release/gif-search "{{bin}}/gif"
    install -d "{{home}}/.local/share/applications"
    printf '[Desktop Entry]\nType=Application\nName=gif-search\nComment=Search GIFs and copy them\nExec=%s\nTerminal=false\nCategories=Graphics;Utility;\n' "{{bin}}/gif" > "{{home}}/.local/share/applications/gif.desktop"

# Remove the `gif` command and the desktop entry
uninstall:
    rm -f "{{bin}}/gif"
    rm -f "{{home}}/.local/share/applications/gif.desktop"

# Reclaim disk: cargo never deletes old artifact variants or leaked rustc temp dirs
prune days="7":
    #!/usr/bin/env bash
    set -euo pipefail
    before=$(du -sh target 2>/dev/null | cut -f1 || echo "0")
    find target -type d -path '*/build/*/out/rustc*' -prune -exec rm -rf {} + 2>/dev/null || true
    find target -mindepth 3 -maxdepth 4 -type d -mtime +{{days}} \
        \( -path '*/build/*' -o -path '*/.fingerprint/*' \) -exec rm -rf {} + 2>/dev/null || true
    echo "target: $before -> $(du -sh target 2>/dev/null | cut -f1)"
