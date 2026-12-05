//! Writes the macOS app bundle's `Info.plist`.
//!
//! `just install` runs this on macOS after copying the release binary into `Contents/MacOS`.
//! The library function behind it is unit-tested on every platform.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn main() {
    let Some(app) = std::env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: gif-bundle <app bundle directory>");
        std::process::exit(2);
    };
    if let Err(error) = gif_search::bundle::write_info_plist(&app) {
        eprintln!("cannot write {}: {error}", app.display());
        std::process::exit(1);
    }
}
