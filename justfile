_default:
    @just --list

# Setup the project
setup: 
    uv sync

# Install git-check globally
install: setup
    uv tool install . --force

# Uninstall git-check
uninstall:
    uv tool uninstall gif-search

# Install dev version with --editable flag
dev: setup
    uv tool install . --editable --force
