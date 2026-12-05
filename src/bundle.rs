//! The macOS app bundle: the `Info.plist` that makes the installed directory launchable.
//!
//! `just install` copies the release binary into `Contents/MacOS` and runs the `gif-bundle`
//! helper, which calls [`write_info_plist`]. The same function is unit-tested on every platform.

use std::fs;
use std::io;
use std::path::Path;

/// The executable inside `Contents/MacOS`, matching the installed command name.
pub const EXECUTABLE: &str = "gif";
/// The reverse-DNS bundle identifier.
pub const BUNDLE_ID: &str = "com.gifsearch.gif-search";
/// The human name Spotlight and Launchpad show.
pub const DISPLAY_NAME: &str = "gif-search";

/// The bundle's `Info.plist`. The version comes from the crate so an install never drifts.
pub fn info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>{EXECUTABLE}</string>
    <key>CFBundleIdentifier</key>
    <string>{BUNDLE_ID}</string>
    <key>CFBundleName</key>
    <string>{DISPLAY_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>{DISPLAY_NAME}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#,
        version = env!("CARGO_PKG_VERSION")
    )
}

/// Writes `Contents/Info.plist` inside `app_dir`, creating the bundle directories.
pub fn write_info_plist(app_dir: &Path) -> io::Result<()> {
    let contents = app_dir.join("Contents");
    fs::create_dir_all(&contents)?;
    fs::write(contents.join("Info.plist"), info_plist())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_info_plist_names_the_executable_identifier_and_crate_version() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("test.app");
        write_info_plist(&app).unwrap();

        let plist = fs::read_to_string(app.join("Contents/Info.plist")).unwrap();
        for key in [
            "CFBundleExecutable",
            "CFBundleIdentifier",
            "CFBundleName",
            "CFBundleDisplayName",
            "CFBundlePackageType",
            "CFBundleShortVersionString",
            "CFBundleVersion",
            "NSHighResolutionCapable",
        ] {
            assert!(
                plist.contains(&format!("<key>{key}</key>")),
                "missing {key}:\n{plist}"
            );
        }
        assert!(plist.contains(&format!("<string>{EXECUTABLE}</string>")));
        assert!(plist.contains(&format!("<string>{BUNDLE_ID}</string>")));
        assert!(plist.contains(&format!("<string>{DISPLAY_NAME}</string>")));
        assert!(plist.contains("<string>APPL</string>"));
        assert!(plist.contains("<true/>"));
        assert!(
            plist.contains(env!("CARGO_PKG_VERSION")),
            "the plist carries the crate version"
        );
    }
}
