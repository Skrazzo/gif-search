//! Guards the single-source rule for tests: no test may restate a production default.
//!
//! Run by `just test` (and therefore the pre-commit hook). Every forbidden string is derived
//! from the production source, so changing a default never changes this test — only tests
//! that copied the old default fail.

mod common;

use std::fs;
use std::path::Path;

use common::{relative_to_manifest, rust_sources};
use gif_search::app::WINDOW_SIZE;
use gif_search::config::{DEFAULT_GRID_MIN_SIDE, DEFAULT_PER_PAGE};
use gif_search::keybinds::{self, Keybinds};
use gif_search::theme::palette;
use gif_search::ui::footer;

/// Every test source, `tests/common/` included, as `(relative path, contents)`.
fn test_sources() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    rust_sources(&dir)
        .into_iter()
        .map(|path| (relative_to_manifest(&path), path))
        .filter(|(name, _)| name != "tests/no_duplicated_defaults.rs")
        .map(|(name, path)| {
            let source = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            (name, source)
        })
        .collect()
}

/// Every literal a test must derive from its source instead of copying.
fn forbidden_defaults() -> Vec<(String, String)> {
    let mut out = vec![
        (
            "the default page size".to_string(),
            format!("per_page = {DEFAULT_PER_PAGE}"),
        ),
        (
            "the default grid minimum side".to_string(),
            format!("grid_min_side = {DEFAULT_GRID_MIN_SIDE}"),
        ),
    ];

    for (role, hex) in palette::DEFAULTS {
        out.push((format!("the default {role:?} colour"), hex.to_string()));
    }

    for (name, combos) in keybinds::DEFAULTS {
        // Mirrors the two forms `config::default_combos_item` writes.
        let line = match combos {
            [single] => format!("{name} = \"{single}\""),
            _ => format!(
                "{name} = [{}]",
                combos
                    .iter()
                    .map(|combo| format!("\"{combo}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        out.push((format!("the default {name:?} binding"), line));
    }

    for hint in footer::hints(&Keybinds::default(), footer::Screen::Home).split("  ·  ") {
        out.push((
            format!("the default footer hint {hint:?}"),
            hint.to_string(),
        ));
    }

    out.push((
        "the default window size".to_string(),
        format!("{}, {}", WINDOW_SIZE.0, WINDOW_SIZE.1),
    ));

    out
}

#[test]
fn tests_do_not_repeat_production_defaults() {
    let defaults = forbidden_defaults();
    let mut failures = Vec::new();

    for (file, source) in test_sources() {
        for (label, literal) in &defaults {
            if source.contains(literal) {
                failures.push(format!("{file} repeats {label}: {literal:?}"));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "derive defaults from their production source instead:\n{}",
        failures.join("\n")
    );
}
