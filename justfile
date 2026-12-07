# gif-search project tasks. Bare `just` lists them.
#
# Recipes are non-interactive and exit non-zero on failure: hooks and agents call them.

set windows-shell := ["powershell.exe", "-NoProfile", "-Command"]

home := env_var_or_default("HOME", "/tmp")
bin := home / ".local" / "bin"

# List available recipes
[private]
default:
    @just --list

# Build the release executables
build:
    cargo build --release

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
[unix]
setup:
    cargo fetch
    chmod +x .githooks/pre-commit
    git config core.hooksPath .githooks

# Fetch dependencies and enable the git hooks
[windows]
setup:
    cargo fetch
    git config core.hooksPath .githooks

# Release build, install the `gif` command and the desktop entry (an app bundle on macOS)
[unix]
install: build
    #!/usr/bin/env bash
    set -euo pipefail
    install -d "{{bin}}"
    install -m 755 target/release/gif-search "{{bin}}/gif"
    if [ "$(uname -s)" = "Darwin" ]; then
        app="{{home}}/Applications/gif-search.app"
        install -d "$app/Contents/MacOS"
        install -m 755 target/release/gif-search "$app/Contents/MacOS/gif"
        target/release/gif-bundle "$app"
    else
        install -d "{{home}}/.local/share/applications"
        printf '[Desktop Entry]\nType=Application\nName=gif-search\nComment=Search GIFs and copy them\nExec=%s\nTerminal=false\nCategories=Graphics;Utility;\n' "{{bin}}/gif" > "{{home}}/.local/share/applications/gif.desktop"
    fi

# Install gif.exe in the current user's local programs directory
[windows]
install: build
    $ErrorActionPreference = 'Stop'; $directory = Join-Path $env:LOCALAPPDATA 'Programs/gif-search'; New-Item -ItemType Directory -Force -Path $directory > $null; Copy-Item -LiteralPath 'target/release/gif-search.exe' -Destination (Join-Path $directory 'gif.exe') -Force

# Remove the `gif` command, the desktop entry and the macOS app bundle
[unix]
uninstall:
    #!/usr/bin/env bash
    set -euo pipefail
    rm -f "{{bin}}/gif"
    rm -f "{{home}}/.local/share/applications/gif.desktop"
    rm -rf "{{home}}/Applications/gif-search.app"

# Remove the installed Windows command
[windows]
uninstall:
    $ErrorActionPreference = 'Stop'; $exe = Join-Path $env:LOCALAPPDATA 'Programs/gif-search/gif.exe'; if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }

# Reclaim disk: cargo never deletes old artifact variants or leaked rustc temp dirs
[unix]
prune days="7":
    #!/usr/bin/env bash
    set -euo pipefail
    before=$(du -sh target 2>/dev/null | cut -f1 || echo "0")
    find target -type d -path '*/build/*/out/rustc*' -prune -exec rm -rf {} + 2>/dev/null || true
    find target -mindepth 3 -maxdepth 4 -type d -mtime +{{days}} \
        \( -path '*/build/*' -o -path '*/.fingerprint/*' \) -exec rm -rf {} + 2>/dev/null || true
    echo "target: $before -> $(du -sh target 2>/dev/null | cut -f1)"
