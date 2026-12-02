//! Startup requirements over an injected environment.

use std::path::PathBuf;

use gif_search::requirements::{Env, Os, Session, check};

/// Builds an environment whose single PATH entry is `/usr/bin`, with the given tools and
/// whether each is executable.
fn env(os: Os, session: Session, tools: &[(&str, bool)]) -> Env {
    let entries: Vec<(PathBuf, bool)> = tools
        .iter()
        .map(|(name, executable)| (PathBuf::from("/usr/bin").join(name), *executable))
        .collect();
    Env {
        os,
        session,
        path: vec![PathBuf::from("/usr/bin")],
        is_executable: Box::new(move |path| {
            entries
                .iter()
                .any(|(candidate, executable)| *executable && candidate == path)
        }),
    }
}

fn names(env: &Env) -> Vec<String> {
    check(env)
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|missing| missing.name.to_string())
        .collect()
}

#[test]
fn linux_wayland_with_wl_copy_is_ok() {
    let environment = env(
        Os::Linux,
        Session::Wayland,
        &[("magick", true), ("wl-copy", true)],
    );

    assert!(check(&environment).is_ok());
}

#[test]
fn linux_wayland_without_wl_copy_reports_it() {
    let environment = env(Os::Linux, Session::Wayland, &[("magick", true)]);

    let missing = check(&environment).unwrap_err();

    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].name, "wl-copy");
    assert!(
        missing[0].hint.contains("wl-clipboard"),
        "hint should mention the package: {}",
        missing[0].hint
    );
}

#[test]
fn linux_x11_accepts_xclip_or_xsel() {
    let xclip = env(
        Os::Linux,
        Session::X11,
        &[("magick", true), ("xclip", true)],
    );
    let xsel = env(Os::Linux, Session::X11, &[("magick", true), ("xsel", true)]);

    assert!(check(&xclip).is_ok());
    assert!(check(&xsel).is_ok());
}

#[test]
fn linux_x11_without_either_reports_a_clipboard_tool() {
    let environment = env(Os::Linux, Session::X11, &[("magick", true)]);

    let missing = check(&environment).unwrap_err();

    assert_eq!(missing.len(), 1);
    assert!(
        missing[0].name.contains("xclip") && missing[0].name.contains("xsel"),
        "got {:?}",
        missing[0].name
    );
}

#[test]
fn macos_needs_no_clipboard_tool() {
    let environment = env(Os::MacOs, Session::X11, &[("magick", true)]);

    assert!(check(&environment).is_ok());
}

#[test]
fn missing_and_non_executable_magick_are_both_missing() {
    for environment in [
        env(Os::Linux, Session::Wayland, &[("wl-copy", true)]),
        env(
            Os::Linux,
            Session::Wayland,
            &[("magick", false), ("wl-copy", true)],
        ),
    ] {
        let missing = check(&environment).unwrap_err();

        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].name, "magick");
        assert!(
            missing[0].hint.contains("imagemagick"),
            "hint should name the package: {}",
            missing[0].hint
        );
    }
}

#[test]
fn both_missing_are_listed_in_a_deterministic_order() {
    let environment = env(Os::Linux, Session::Wayland, &[]);

    assert_eq!(names(&environment), ["magick", "wl-copy"]);
}

#[test]
fn every_requirement_present_is_ok() {
    let environment = env(
        Os::Linux,
        Session::X11,
        &[("magick", true), ("xsel", true), ("xclip", true)],
    );

    assert!(check(&environment).is_ok());
}
