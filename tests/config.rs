//! Config file: creation, seeding, clamping, environment precedence and errors.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{config_file, no_env};
use gif_search::config::{self, Config, ConfigError, DEFAULT_PER_PAGE, MAX_PER_PAGE, MIN_PER_PAGE};
use gif_search::keybinds::{self, Action, Combo, Keybinds};
use gif_search::theme::palette;

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn missing_file_is_created_with_every_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(
        config,
        Config::default(),
        "every parsed value is the default"
    );

    let text = read(&path);
    assert!(text.contains(&format!(
        "grid_min_side = {}",
        config::DEFAULT_GRID_MIN_SIDE
    )));
    assert!(
        text.contains(&format!("per_page = {DEFAULT_PER_PAGE}")),
        "created config lacks the default page size:\n{text}"
    );
    for table in ["[colors]", "[keybinds]"] {
        assert!(
            text.contains(table),
            "created config lacks {table}:\n{text}"
        );
    }
    for (role, _) in palette::DEFAULTS {
        assert!(
            text.contains(&format!("\n{role} = ")),
            "created config lacks the {role:?} colour:\n{text}"
        );
    }
    for (name, _) in keybinds::DEFAULTS {
        assert!(
            text.contains(&format!("\n{name} = ")),
            "created config lacks the {name:?} binding:\n{text}"
        );
    }

    // Reloading from disk proves every seeded value parses back to the single default source.
    let reloaded = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(reloaded, Config::default());
}

#[test]
fn thumbnail_minimum_is_seeded_and_invalid_values_are_rejected() {
    let (_dir, path) = config_file("# keep this comment\n");
    let config = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(config.grid_min_side, config::DEFAULT_GRID_MIN_SIDE);
    let text = read(&path);
    assert!(text.contains("# keep this comment"));
    assert!(text.contains(&format!("grid_min_side = {}", config.grid_min_side)));

    for invalid in ["0", "-1", "200.5", "4294967296"] {
        fs::write(&path, format!("grid_min_side = {invalid}\n")).unwrap();
        assert!(matches!(
            Config::load_with_env(&path, &no_env),
            Err(ConfigError::InvalidValue { key, .. }) if key == "grid_min_side"
        ));
    }
}

#[test]
fn legacy_column_count_migrates_to_the_matching_default_window_thumbnail_minimum() {
    let (_dir, path) = config_file("# keep this\ngrid_columns = 6 # layout\n");
    let config = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(config.grid_min_side, 164);
    let text = read(&path);
    assert!(!text.contains("grid_columns"));
    assert!(text.contains("# keep this\ngrid_min_side = 164 # layout"));
    assert_eq!(Config::load_with_env(&path, &no_env).unwrap(), config);
}

#[test]
fn startup_search_preferences_are_seeded_and_invalid_values_are_rejected() {
    use config::{DEFAULT_DEBOUNCE_MS, DEFAULT_FOCUS_SEARCH_ON_STARTUP};

    let (_dir, path) = config_file("# keep this comment\n");
    let config = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(config.debounce_ms, DEFAULT_DEBOUNCE_MS);
    assert_eq!(
        config.focus_search_on_startup,
        DEFAULT_FOCUS_SEARCH_ON_STARTUP
    );
    let text = read(&path);
    assert!(text.contains("# keep this comment"));
    assert!(text.contains(&format!("debounce_ms = {DEFAULT_DEBOUNCE_MS}")));
    assert!(text.contains(&format!(
        "focus_search_on_startup = {DEFAULT_FOCUS_SEARCH_ON_STARTUP}"
    )));

    for invalid in ["0", "-1", "200.5", "\"1000\""] {
        fs::write(&path, format!("debounce_ms = {invalid}\n")).unwrap();
        assert!(
            matches!(
                Config::load_with_env(&path, &no_env),
                Err(ConfigError::InvalidValue { key, .. }) if key == "debounce_ms"
            ),
            "{invalid} is rejected"
        );
    }

    for invalid in ["1", "\"true\"", "\"yes\""] {
        fs::write(&path, format!("focus_search_on_startup = {invalid}\n")).unwrap();
        assert!(
            matches!(
                Config::load_with_env(&path, &no_env),
                Err(ConfigError::InvalidValue { key, .. }) if key == "focus_search_on_startup"
            ),
            "{invalid} is rejected"
        );
    }

    let (_dir, path) = config_file("debounce_ms = 250\nfocus_search_on_startup = true\n");
    let config = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(config.debounce_ms, 250);
    assert!(config.focus_search_on_startup);
    // Seeding a missing colour/table must not rewrite the valid custom values.
    let reloaded = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(reloaded, config);
}

#[test]
fn missing_parent_directories_are_created() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gif-search").join("config.toml");

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(config, Config::default());
    assert!(path.exists(), "config file was created with its directory");
}

#[test]
fn env_api_key_beats_the_file_and_is_never_written() {
    let (_dir, path) = config_file("api_key = \"file-key\"\n");
    let env = |name: &str| (name == "KLIPY_API_KEY").then(|| "env-key".to_string());

    let config = Config::load_with_env(&path, &env).unwrap();

    assert_eq!(config.api_key.as_deref(), Some("env-key"));
    let text = read(&path);
    assert!(text.contains("file-key"), "file value must stay: {text}");
    assert!(
        !text.contains("env-key"),
        "env value must not be written: {text}"
    );
}

#[test]
fn a_blank_api_key_in_the_file_counts_as_missing() {
    for blank in ["", "   "] {
        let (_dir, path) = config_file(&format!("api_key = \"{blank}\"\n"));

        let config = Config::load_with_env(&path, &no_env).unwrap();

        assert_eq!(config.api_key, None, "{blank:?} is no key");
    }
}

#[test]
fn missing_per_page_is_inserted_with_the_default() {
    let (_dir, path) = config_file("api_key = \"k\"\n");

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(config.per_page, DEFAULT_PER_PAGE);
    assert!(read(&path).contains(&format!("per_page = {DEFAULT_PER_PAGE}")));
}

#[test]
fn per_page_is_clamped_and_the_clamped_value_persisted() {
    let (_dir, low) = config_file("per_page = 1\n");
    assert_eq!(
        Config::load_with_env(&low, &no_env).unwrap().per_page,
        MIN_PER_PAGE
    );
    assert!(read(&low).contains(&format!("per_page = {MIN_PER_PAGE}")));

    let (_dir, high) = config_file("per_page = 999\n");
    assert_eq!(
        Config::load_with_env(&high, &no_env).unwrap().per_page,
        MAX_PER_PAGE
    );
    assert!(read(&high).contains(&format!("per_page = {MAX_PER_PAGE}")));
}

#[test]
fn seeding_preserves_comments_unknown_keys_and_existing_values() {
    let original = "\
# top comment
per_page = 12 # inline comment
unknown_setting = \"keep me\"

[colors]
# my background
background = \"#000000\"
custom = \"#123456\"

[keybinds]
copy = \"ctrl+k\"
";
    let (_dir, path) = config_file(original);

    let config = Config::load_with_env(&path, &no_env).unwrap();

    let mut expected = Config::default();
    expected.per_page = 12;
    expected.colors.background = palette::parse_hex("#000000").unwrap();
    expected
        .keybinds
        .set(Action::Copy, vec![Combo::parse("ctrl+k").unwrap()]);
    assert_eq!(config, expected);

    let text = read(&path);
    for preserved in [
        "# top comment",
        "per_page = 12 # inline comment",
        "unknown_setting = \"keep me\"",
        "# my background",
        "background = \"#000000\"",
        "custom = \"#123456\"",
        "copy = \"ctrl+k\"",
    ] {
        assert!(
            text.contains(preserved),
            "seeding changed {preserved:?}:\n{text}"
        );
    }
    assert!(
        text.contains("accent = "),
        "missing colour role inserted:\n{text}"
    );
    assert!(
        text.contains("move_left = "),
        "missing keybinding action inserted:\n{text}"
    );
}

#[test]
fn malformed_toml_is_an_error_and_leaves_the_file_untouched() {
    let broken = "per_page = = 24\n";
    let (_dir, path) = config_file(broken);

    let err = Config::load_with_env(&path, &no_env).unwrap_err();

    assert!(matches!(err, ConfigError::Malformed { .. }), "got {err:?}");
    assert_eq!(read(&path), broken);
}

#[test]
fn wrong_per_page_type_is_an_error_not_a_silent_default() {
    let (_dir, path) = config_file("per_page = \"24\"\n");

    let err = Config::load_with_env(&path, &no_env).unwrap_err();

    assert!(
        matches!(err, ConfigError::InvalidValue { .. }),
        "got {err:?}"
    );
}

#[test]
fn two_loads_in_a_row_are_stable() {
    let (_dir, path) = config_file("# keep\nunknown = 1\n");

    let first = Config::load_with_env(&path, &no_env).unwrap();
    let after_first = read(&path);
    let second = Config::load_with_env(&path, &no_env).unwrap();
    let after_second = read(&path);

    assert_eq!(first, second);
    assert_eq!(after_first, after_second, "second load rewrote the file");
    assert_eq!(after_second.matches("per_page").count(), 1);
}

#[test]
fn a_config_without_the_rename_binding_gets_its_default_filled_in() {
    let (_dir, path) = config_file("[keybinds]\ncopy = \"ctrl+k\"\n");

    let config = Config::load_with_env(&path, &no_env).unwrap();

    assert_eq!(
        config.keybinds.get(Action::Rename),
        Keybinds::default().get(Action::Rename)
    );
    let reloaded = Config::load_with_env(&path, &no_env).unwrap();
    assert_eq!(reloaded, config, "the filled-in binding is written back");
    assert!(read(&path).contains(&format!("{} = ", Action::Rename.name())));
}

/// `default_path` reads the process environment, so the check runs in a child copy of this test
/// binary with temporary config environment variables set on the child only.
#[test]
fn the_default_config_path_uses_the_platform_config_directory() {
    const NAME: &str = "the_default_config_path_uses_the_platform_config_directory";
    const CHILD: &str = "GIF_SEARCH_DEFAULT_PATH_CHILD";
    const EXPECTED: &str = "GIF_SEARCH_DEFAULT_PATH_EXPECTED";
    if std::env::var_os(CHILD).is_some() {
        let expected = PathBuf::from(std::env::var_os(EXPECTED).expect("the parent sets EXPECTED"));
        assert_eq!(config::default_path(), expected);
        return;
    }

    fn run_child(name: &str, expected: &Path, vars: &[(&str, &Path)], remove: &[&str]) {
        const CHILD: &str = "GIF_SEARCH_DEFAULT_PATH_CHILD";
        const EXPECTED: &str = "GIF_SEARCH_DEFAULT_PATH_EXPECTED";
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", name])
            .env(CHILD, "1")
            .env(EXPECTED, expected);
        for (key, value) in vars {
            command.env(key, value);
        }
        for key in remove {
            command.env_remove(key);
        }
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "child failed:\n{stdout}");
        // A filter that matched nothing would also exit 0.
        assert!(
            stdout.contains("1 passed"),
            "the child ran the check:\n{stdout}"
        );
    }

    let home = tempfile::tempdir().unwrap();
    let xdg = tempfile::tempdir().unwrap();
    let app_data = tempfile::tempdir().unwrap();
    let profile = tempfile::tempdir().unwrap();
    let base_vars: [(&str, &Path); 3] = [
        ("HOME", home.path()),
        ("APPDATA", app_data.path()),
        ("XDG_CONFIG_HOME", xdg.path()),
    ];

    if cfg!(windows) {
        // APPDATA wins when set.
        run_child(
            NAME,
            &app_data.path().join("gif-search/config.toml"),
            &[
                base_vars[0],
                base_vars[1],
                base_vars[2],
                ("USERPROFILE", profile.path()),
            ],
            &[],
        );
        // An empty APPDATA falls back to HOME and must not produce a relative path.
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", NAME])
            .env(CHILD, "1")
            .env(EXPECTED, home.path().join(".config/gif-search/config.toml"))
            .env("HOME", home.path())
            .env("APPDATA", "")
            .env("XDG_CONFIG_HOME", xdg.path())
            .env("USERPROFILE", profile.path());
        let output = command.output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "empty APPDATA child failed:\n{stdout}"
        );
        assert!(stdout.contains("1 passed"), "empty APPDATA ran:\n{stdout}");
        // Without APPDATA or HOME, USERPROFILE is the home.
        run_child(
            NAME,
            &profile.path().join(".config/gif-search/config.toml"),
            &[("USERPROFILE", profile.path())],
            &["APPDATA", "HOME", "XDG_CONFIG_HOME"],
        );
    } else {
        run_child(
            NAME,
            &home.path().join(".config/gif-search/config.toml"),
            &base_vars,
            &[],
        );
    }
}
