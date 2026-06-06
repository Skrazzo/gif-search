_default:
    @just --list

# Setup the project
setup: 
    uv sync

# Install gif-search globally
install: setup
    uv tool install . --force

# Uninstall gif-search
uninstall:
    uv tool uninstall gif-search

# Install dev version with --editable flag
dev: setup
    uv tool install . --editable --force
