//! Guards the palette rule: colour literals live in `src/theme/palette.rs` only.
//!
//! This is a test, not a separate tool: `just lint` runs it by name.

mod common;

use std::path::{Path, PathBuf};

use common::{mask_comments, relative_to_manifest, rust_sources, src_dir};

/// Exactly one file may contain colour literals.
const EXEMPT: &[&str] = &["src/theme/palette.rs"];

#[derive(Debug, PartialEq, Eq)]
struct Finding {
    path: PathBuf,
    line: usize,
    literal: String,
}

fn is_exempt(path: &Path) -> bool {
    EXEMPT.contains(&relative_to_manifest(path).as_str())
}

/// Scans one source file, reporting colour literals outside comments.
fn findings_in(path: &Path, source: &str) -> Vec<Finding> {
    const CONSTRUCTORS: &[&str] = &[
        "rgb(",
        "rgba(",
        "hsl(",
        "hsla(",
        "Color::rgb",
        "Color::hsl",
        "Color::hex",
        "color::rgb(",
        "color::rgba(",
        "color::hsl(",
        "color::hsla(",
        "color::hex(",
    ];

    let masked = mask_comments(source);
    let mut findings = Vec::new();
    if is_exempt(path) {
        return findings;
    }

    for (index, line) in masked.lines().enumerate() {
        let line_number = index + 1;
        let bytes = line.as_bytes();

        for (position, byte) in bytes.iter().enumerate() {
            if *byte != b'#' {
                continue;
            }
            let run = bytes[position + 1..]
                .iter()
                .take_while(|b| b.is_ascii_hexdigit())
                .count();
            let len = if run >= 6 {
                6
            } else if run >= 3 {
                3
            } else {
                continue;
            };
            findings.push(Finding {
                path: path.to_path_buf(),
                line: line_number,
                literal: line[position..position + 1 + len].to_string(),
            });
        }

        for constructor in CONSTRUCTORS {
            let mut start = 0;
            while let Some(offset) = line[start..].find(constructor) {
                let position = start + offset;
                // A qualified `rgba(`/`rgb(` is a pixel or surface API (`ImageCache::rgba`,
                // `cache.rgba`), not paint. The colour spellings `Color::rgba` and `color::rgba(`
                // are matched explicitly above and below.
                let pixel_api = position > 0
                    && (bytes[position - 1] == b'.'
                        || (position > 1 && &bytes[position - 2..position] == b"::"));
                if !pixel_api {
                    findings.push(Finding {
                        path: path.to_path_buf(),
                        line: line_number,
                        literal: constructor.to_string(),
                    });
                }
                start = position + constructor.len();
            }
        }
    }

    findings
}

#[test]
fn reports_hex_literals_outside_comments() {
    let path = Path::new("src/app.rs");
    let findings = findings_in(path, "fn main() {\n    el().fill(\"#123456\");\n}\n");

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].path, PathBuf::from(path));
    assert_eq!(findings[0].line, 2);
    assert_eq!(findings[0].literal, "#123456");
}

#[test]
fn reports_colour_constructors() {
    for source in [
        "rgb(1, 2, 3)",
        "rgba(1, 2, 3, 0.5)",
        "hsl(1)",
        "Color::hex",
        "Color::rgba(1.0, 1.0, 1.0, 0.5)",
        "color::hsl(1.0, 0.5, 0.5)",
    ] {
        let findings = findings_in(Path::new("src/ui/grid.rs"), source);
        assert_eq!(findings.len(), 1, "{source:?} was not reported");
    }
}

#[test]
fn qualified_pixel_constructors_are_not_paint() {
    let source = "\
let a = cache.rgba(1, 1, vec![0]);
let b = ImageCache::rgba(1, 1, vec![0]);
";
    assert_eq!(findings_in(Path::new("src/ui/media.rs"), source), []);
}

#[test]
fn comments_are_not_paint() {
    let source = "\
// #123456 and rgb(1, 2, 3)
fn main() {}
/* #ff0000 in a block comment */
";
    assert_eq!(findings_in(Path::new("src/app.rs"), source), []);
}

#[test]
fn reports_the_correct_line_and_path() {
    let path = Path::new("src/ui/footer.rs");
    let source = "fn view() {\n    let a = 1;\n    let c = \"#fff\";\n}\n";

    let findings = findings_in(path, source);

    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, 3);
    assert_eq!(findings[0].path, PathBuf::from(path));
}

#[test]
fn the_palette_module_is_the_only_exemption() {
    let source = "const BACKGROUND: &str = \"#123456\";\n";
    assert_eq!(
        findings_in(Path::new("src/theme/palette.rs"), source),
        [],
        "the palette file is exempt"
    );
}

#[test]
fn crate_has_no_hardcoded_colours() {
    let mut failures = Vec::new();
    for path in rust_sources(&src_dir()) {
        if is_exempt(&path) {
            continue;
        }
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        failures.extend(findings_in(&path, &source));
    }

    assert!(
        failures.is_empty(),
        "colour literals outside src/theme/palette.rs:\n{}",
        failures
            .iter()
            .map(|f| format!("  {}:{} {}", f.path.display(), f.line, f.literal))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
