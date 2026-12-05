//! Guards the single media path: only `src/ui/media.rs` may decode or fetch grid media.
//!
//! This is a test, not a separate tool, so `just test` runs it with everything else.

use std::path::{Path, PathBuf};

/// Exactly one file may drive Rune's image cache or the scroll-offset watcher.
const EXEMPT: &str = "src/ui/media.rs";

/// The calls that must stay in the media module.
const FORBIDDEN: &[&str] = &[
    "ImageCache::",
    ".file(",
    ".file_scaled",
    "cache.load(",
    ".load_scaled",
    "on_scroll_offset",
];

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let entries = std::fs::read_dir(&current)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", current.display()));
        for entry in entries {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn relative_to_manifest(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn is_exempt(path: &Path) -> bool {
    relative_to_manifest(path) == EXEMPT
}

/// Replaces `//` and nested `/* */` comments with spaces, preserving line breaks and columns.
fn mask_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut index = 0;
    let mut block_depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while index < chars.len() {
        let c = chars[index];
        let next = chars.get(index + 1).copied();

        if block_depth > 0 {
            if c == '*' && next == Some('/') {
                block_depth -= 1;
                out.push_str("  ");
                index += 2;
            } else if c == '/' && next == Some('*') {
                block_depth += 1;
                out.push_str("  ");
                index += 2;
            } else {
                out.push(if c == '\n' { '\n' } else { ' ' });
                index += 1;
            }
            continue;
        }

        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            index += 1;
            continue;
        }

        match (c, next) {
            ('/', Some('/')) => {
                while index < chars.len() && chars[index] != '\n' {
                    out.push(' ');
                    index += 1;
                }
            }
            ('/', Some('*')) => {
                block_depth = 1;
                out.push_str("  ");
                index += 2;
            }
            ('"', _) => {
                in_string = true;
                out.push(c);
                index += 1;
            }
            _ => {
                out.push(c);
                index += 1;
            }
        }
    }

    out
}

/// `(path, line, call)` for every forbidden call outside the media module.
fn findings_in(path: &Path, source: &str) -> Vec<(PathBuf, usize, String)> {
    if is_exempt(path) {
        return Vec::new();
    }
    let masked = mask_comments(source);
    let mut findings = Vec::new();
    for (index, line) in masked.lines().enumerate() {
        for call in FORBIDDEN {
            if line.contains(call) {
                findings.push((path.to_path_buf(), index + 1, (*call).to_string()));
            }
        }
    }
    findings
}

#[test]
fn reports_a_decode_outside_the_media_module() {
    let path = Path::new("src/app.rs");
    let findings = findings_in(path, "let image = cache.file(&path, 1.0, 1.0);\n");
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].1, 1);
    assert_eq!(findings[0].2, ".file(");
}

#[test]
fn reports_a_remote_load_and_a_scroll_watcher() {
    for source in [
        "let image = cache.load(bytes);",
        "let image = cache.load_scaled_with_limits(bytes, 1.0, 1.0, limits);",
        "let image = cache.file_scaled_with_limits(&path, 1.0, 1.0, limits);",
        "let media = ImageCache::new(waker);",
        ".on_scroll_offset(|pos| watch(pos))",
    ] {
        assert_eq!(
            findings_in(Path::new("src/ui/grid.rs"), source).len(),
            1,
            "{source:?} was not reported"
        );
    }
}

#[test]
fn comments_are_not_code() {
    let source = "\
// let image = cache.file(&path, 1.0, 1.0);
/* ImageCache::new(waker) and on_scroll_offset */
fn view() {}
";
    assert_eq!(findings_in(Path::new("src/app.rs"), source), []);
}

#[test]
fn the_media_module_is_the_only_exemption() {
    let source = "let image = cache.file(&path, 1.0, 1.0);\n";
    assert_eq!(findings_in(Path::new(EXEMPT), source), []);
}

#[test]
fn only_one_module_touches_media() {
    let mut failures = Vec::new();
    for path in rust_sources(&src_dir()) {
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        failures.extend(findings_in(&path, &source));
    }

    assert!(
        failures.is_empty(),
        "media decoded or watched outside {EXEMPT}:\n{}",
        failures
            .iter()
            .map(|(path, line, call)| format!("  {}:{line} {call}", path.display()))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
