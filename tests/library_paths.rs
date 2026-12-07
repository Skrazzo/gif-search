//! Library path expansion, validation and directory creation.

use std::fs;
use std::path::{Path, PathBuf};

use gif_search::config::Config;
use gif_search::library::paths::{self, DEFAULT_NAME};
use tempfile::TempDir;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

fn env_var<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.to_string())
    }
}

fn home_env(home: &Path) -> impl Fn(&str) -> Option<String> + '_ {
    let home = home.to_string_lossy().into_owned();
    move |name| (name == "HOME").then(|| home.clone())
}

#[test]
fn without_a_key_the_default_location_is_used_and_not_seeded() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let state = dir.path().join("state");
    let state_value = state.to_string_lossy().into_owned();
    let pairs = [
        ("HOME", "/home/test"),
        ("XDG_STATE_HOME", state_value.as_str()),
    ];
    let env = env_var(&pairs);

    let config = Config::load_with_env(&config_path, &env).unwrap();
    assert_eq!(config.library_path, None);

    let resolved = paths::resolve(config.library_path.as_deref(), &env).unwrap();
    assert_eq!(resolved, state.join(DEFAULT_NAME));
    assert!(resolved.is_dir(), "the library directory is created");

    let text = fs::read_to_string(&config_path).unwrap();
    assert!(
        !text.contains("library_path"),
        "the optional key is not seeded:\n{text}"
    );
}

#[test]
fn a_tilde_path_resolves_under_the_injected_home_and_is_created() {
    let home = tempfile::tempdir().unwrap();
    let env = home_env(home.path());
    let expected = home.path().join("Pictures").join("Gifs");

    let resolved = paths::resolve(Some("~/Pictures/Gifs"), &env).unwrap();

    assert_eq!(resolved, expected);
    assert!(resolved.is_dir());
}

#[test]
fn a_dollar_home_path_resolves_like_a_tilde_path() {
    let home = tempfile::tempdir().unwrap();
    let env = home_env(home.path());
    let tilde = paths::resolve(Some("~/Pictures/Gifs"), &env).unwrap();

    let resolved = paths::resolve(Some("$HOME/Pictures/Gifs"), &env).unwrap();

    assert_eq!(resolved, tilde);
    assert!(resolved.is_dir());
}

#[test]
fn a_dot_dot_component_is_resolved_lexically() {
    let home = tempfile::tempdir().unwrap();
    let env = home_env(home.path());

    let resolved = paths::resolve(Some("~/Pictures/../Gifs"), &env).unwrap();

    assert_eq!(resolved, home.path().join("Gifs"));
    assert!(resolved.is_dir());
}

#[test]
fn a_path_under_a_file_cannot_be_created_and_is_named() {
    let home = tempfile::tempdir().unwrap();
    let file = home.path().join("not-a-directory");
    fs::write(&file, b"x").unwrap();
    let target = file.join("Gifs");
    let env = home_env(home.path());

    let error = paths::resolve(Some(target.to_str().unwrap()), &env).unwrap_err();

    let message = error.to_string();
    assert!(
        message.contains(&target.to_string_lossy().to_string()),
        "{message}"
    );
    assert!(
        error.to_string().contains("create") || error.to_string().contains("cannot"),
        "{message}"
    );
}

#[test]
fn a_relative_value_is_refused_and_named() {
    let home = tempfile::tempdir().unwrap();
    let env = home_env(home.path());

    let error = paths::resolve(Some("Pictures/Gifs"), &env).unwrap_err();

    let message = error.to_string();
    assert!(message.contains("Pictures/Gifs"), "{message}");
    assert!(message.to_lowercase().contains("absolute"), "{message}");
}

#[test]
fn a_path_that_is_a_file_is_refused_and_named() {
    let home = tempfile::tempdir().unwrap();
    let existing = home.path().join("not-a-directory");
    fs::write(&existing, b"x").unwrap();
    let env = home_env(home.path());

    let error = paths::resolve(Some(existing.to_str().unwrap()), &env).unwrap_err();

    let message = error.to_string();
    assert!(message.contains(&existing.to_string_lossy().to_string()));
    assert!(existing.is_file(), "the file is left alone");
}

#[cfg(unix)]
#[test]
fn an_unwritable_directory_is_refused_and_named() {
    let home = tempfile::tempdir().unwrap();
    let locked = home.path().join("locked");
    fs::create_dir(&locked).unwrap();
    let mut permissions = fs::metadata(&locked).unwrap().permissions();
    permissions.set_mode(0o555);
    fs::set_permissions(&locked, permissions).unwrap();
    let env = home_env(home.path());

    let error = paths::resolve(Some(locked.to_str().unwrap()), &env).unwrap_err();

    let message = error.to_string();
    assert!(message.contains(&locked.to_string_lossy().to_string()));

    let mut permissions = fs::metadata(&locked).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&locked, permissions).unwrap();
}

#[cfg(unix)]
#[test]
fn a_directory_writable_only_by_others_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let locked = home.path().join("locked");
    fs::create_dir(&locked).unwrap();
    // The owner may not write; the group may. The owner's bits are the ones that apply.
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o575)).unwrap();
    let env = home_env(home.path());

    let result = paths::resolve(Some(locked.to_str().unwrap()), &env);

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.unwrap_err();
    assert!(
        matches!(error, paths::LibraryPathError::Unwritable { .. }),
        "{error:?}"
    );
    assert_eq!(
        fs::read_dir(&locked).unwrap().count(),
        0,
        "the check leaves nothing behind"
    );
}

#[test]
fn a_writable_directory_is_accepted_and_left_empty() {
    let home = tempfile::tempdir().unwrap();
    let library = home.path().join("library");
    fs::create_dir(&library).unwrap();
    let env = home_env(home.path());

    let resolved = paths::resolve(Some(library.to_str().unwrap()), &env).unwrap();

    assert_eq!(resolved, library);
    assert_eq!(
        fs::read_dir(&library).unwrap().count(),
        0,
        "the probe is removed"
    );
}

#[test]
fn resolving_twice_is_idempotent() {
    let home = tempfile::tempdir().unwrap();
    let env = home_env(home.path());

    let first = paths::resolve(Some("~/Gifs"), &env).unwrap();
    let second = paths::resolve(Some("~/Gifs"), &env).unwrap();

    assert_eq!(first, second);
    assert!(first.is_dir());
    let entries: Vec<PathBuf> = fs::read_dir(&first)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(entries.is_empty(), "no stray files: {entries:?}");
}

#[test]
fn the_default_falls_back_to_local_state_when_xdg_is_unset() {
    let home = TempDir::new().unwrap();
    let env = home_env(home.path());

    let resolved = paths::resolve(None, &env).unwrap();

    assert_eq!(
        resolved,
        home.path().join(".local").join("state").join(DEFAULT_NAME)
    );
    assert!(resolved.is_dir());
}

#[cfg(windows)]
#[test]
fn windows_keeps_the_library_under_local_app_data() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().to_str().unwrap();
    let pairs = [("LOCALAPPDATA", local), ("USERPROFILE", r"C:\unused")];
    let env = env_var(&pairs);
    let library = paths::resolve(None, &env).unwrap();
    assert_eq!(library, dir.path().join(DEFAULT_NAME).join("library"));
    assert!(library.is_dir());
}

#[cfg(windows)]
#[test]
fn windows_falls_back_to_the_user_profile_when_local_app_data_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().to_str().unwrap();
    let pairs = [("USERPROFILE", profile)];
    let env = env_var(&pairs);
    let library = paths::resolve(None, &env).unwrap();
    assert_eq!(
        library,
        dir.path()
            .join("AppData")
            .join("Local")
            .join(DEFAULT_NAME)
            .join("library")
    );
    assert!(library.is_dir());
}

#[cfg(windows)]
#[test]
fn windows_ignores_an_empty_local_app_data_value() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().to_str().unwrap();
    let pairs = [("LOCALAPPDATA", ""), ("USERPROFILE", profile)];
    let env = env_var(&pairs);
    let library = paths::resolve(None, &env).unwrap();
    assert_eq!(
        library,
        dir.path()
            .join("AppData")
            .join("Local")
            .join(DEFAULT_NAME)
            .join("library")
    );
    assert!(library.is_dir());
}

#[cfg(windows)]
#[test]
fn windows_expands_a_backslash_path_under_the_user_profile() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().to_str().unwrap();
    let pairs = [("USERPROFILE", profile)];
    let env = env_var(&pairs);
    assert_eq!(
        paths::resolve(Some(r"~\Pictures\Gifs"), &env).unwrap(),
        dir.path().join("Pictures").join("Gifs")
    );
}

#[cfg(windows)]
#[test]
fn windows_prefers_an_absolute_profile_over_a_msys_home() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().to_str().unwrap();
    let pairs = [("HOME", "/c/Users/me"), ("USERPROFILE", profile)];
    let env = env_var(&pairs);
    for value in ["~/Gifs", "$HOME/Gifs"] {
        assert_eq!(
            paths::resolve(Some(value), &env).unwrap(),
            dir.path().join("Gifs"),
            "{value} uses USERPROFILE, not the MSYS HOME"
        );
    }
}
