_default:
    @just --list

# Setup the project
setup: 
    uv sync

# Install gif-search globally + desktop entry
install: setup
    uv tool install . --force
    just _desktop

# Pull newest and rebuild
update:
    git pull
    just uninstall
    just install

# Write ~/.local/share/applications/gif.desktop
_desktop:
    #!/usr/bin/env bash
    set -euo pipefail
    apps="$HOME/.local/share/applications"
    mkdir -p "$apps"
    bin="$(command -v gif || echo "$HOME/.local/bin/gif")"
    printf '%s\n' \
      '[Desktop Entry]' \
      'Type=Application' \
      'Name=gif' \
      'Comment=Search and copy gifs to clipboard' \
      "Exec=$bin" \
      'Icon=image-x-generic' \
      'Terminal=false' \
      'Categories=Graphics;' \
      > "$apps/gif.desktop"
    update-desktop-database "$apps" 2>/dev/null || true
    echo "Desktop entry -> $apps/gif.desktop"

# Uninstall gif-search + desktop entry
uninstall:
    uv tool uninstall gif-search
    rm -f "$HOME/.local/share/applications/gif.desktop"

# Install dev version with --editable flag
dev: setup
    uv tool install . --editable --force
