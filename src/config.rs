//! Config file: read, seed missing defaults, validate, write back.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use toml_edit::{Array, DocumentMut, Item, Table, Value, value};

use crate::keybinds::{Action, Combo, Keybinds, Platform};
use crate::theme::Palette;
use crate::theme::palette;

pub const DEFAULT_GRID_MIN_SIDE: u32 = 198;

pub const DEFAULT_PER_PAGE: u32 = 24;
pub const MIN_PER_PAGE: u32 = 8;
pub const MAX_PER_PAGE: u32 = 50;

pub const DEFAULT_DEBOUNCE_MS: u32 = 1000;
pub const DEFAULT_FOCUS_SEARCH_ON_STARTUP: bool = false;

/// Everything the app reads from `config.toml`.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub api_key: Option<String>,
    pub per_page: u32,
    pub grid_min_side: u32,
    pub focus_search_on_startup: bool,
    pub debounce_ms: u32,
    /// Optional, never seeded; resolved to a directory by [`crate::library::paths`].
    pub library_path: Option<String>,
    pub colors: Palette,
    pub keybinds: Keybinds,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: None,
            per_page: DEFAULT_PER_PAGE,
            grid_min_side: DEFAULT_GRID_MIN_SIDE,
            focus_search_on_startup: DEFAULT_FOCUS_SEARCH_ON_STARTUP,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            library_path: None,
            colors: Palette::default(),
            keybinds: Keybinds::default(),
        }
    }
}

/// A config problem that must reach the blocking startup modal.
#[derive(Debug)]
pub enum ConfigError {
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },
    Malformed {
        path: PathBuf,
        message: String,
    },
    InvalidValue {
        path: PathBuf,
        key: String,
        expected: &'static str,
    },
    InvalidColour {
        path: PathBuf,
        role: String,
        value: String,
    },
    InvalidKeybinding {
        path: PathBuf,
        value: String,
        message: String,
    },
    UnknownAction {
        path: PathBuf,
        action: String,
    },
    DuplicateBinding {
        path: PathBuf,
        combo: String,
        first: String,
        second: String,
    },
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Unreadable { path, source } => {
                write!(f, "cannot read {}: {source}", path.display())
            }
            ConfigError::Malformed { path, message } => {
                write!(f, "{} is not valid TOML: {message}", path.display())
            }
            ConfigError::InvalidValue {
                path,
                key,
                expected,
            } => {
                write!(
                    f,
                    "{}: invalid {key:?}: expected {expected}",
                    path.display()
                )
            }
            ConfigError::InvalidColour { path, role, value } => {
                write!(
                    f,
                    "{}: invalid colour for {role:?}: {value:?} (expected #rrggbb)",
                    path.display()
                )
            }
            ConfigError::InvalidKeybinding {
                path,
                value,
                message,
            } => {
                write!(
                    f,
                    "{}: invalid keybinding {value:?}: {message}",
                    path.display()
                )
            }
            ConfigError::UnknownAction { path, action } => {
                write!(
                    f,
                    "{}: unknown keybinding action {action:?}",
                    path.display()
                )
            }
            ConfigError::DuplicateBinding {
                path,
                combo,
                first,
                second,
            } => write!(
                f,
                "{}: duplicate keybinding {combo:?}: {first:?} and {second:?} both use it",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

/// The per-user config file, under roaming AppData on Windows.
pub fn default_path() -> PathBuf {
    #[cfg(windows)]
    if let Some(app_data) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
        return PathBuf::from(app_data)
            .join("gif-search")
            .join("config.toml");
    }

    let home = if cfg!(windows) {
        let absolute = |name: &str| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .filter(|value| PathBuf::from(value).is_absolute())
        };
        absolute("HOME")
            .or_else(|| absolute("USERPROFILE"))
            .or_else(|| std::env::var_os("HOME").filter(|value| !value.is_empty()))
            .or_else(|| std::env::var_os("USERPROFILE").filter(|value| !value.is_empty()))
    } else {
        std::env::var_os("HOME").filter(|value| !value.is_empty())
    }
    .map(PathBuf::from)
    .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("gif-search").join("config.toml")
}

/// Writes `api_key` into an existing config file, preserving everything else.
pub fn set_api_key(path: &Path, api_key: &str) -> Result<(), ConfigError> {
    update_existing(path, |document| set_value(document, "api_key", api_key))
}

pub(crate) fn set_preferences(
    path: &Path,
    grid_min_side: u32,
    library_path: Option<&str>,
    debounce_ms: u32,
    focus_search_on_startup: bool,
) -> Result<(), ConfigError> {
    update_existing(path, |document| {
        set_value(document, "grid_min_side", i64::from(grid_min_side));
        set_value(document, "debounce_ms", i64::from(debounce_ms));
        set_value(document, "focus_search_on_startup", focus_search_on_startup);
        if let Some(folder) = library_path {
            set_value(document, "library_path", folder);
        } else {
            document.remove("library_path");
        }
    })
}

fn set_value(document: &mut DocumentMut, key: &str, new_value: impl Into<Value>) {
    let mut new_value = new_value.into();
    if let Some(previous) = document.get(key).and_then(Item::as_value) {
        *new_value.decor_mut() = previous.decor().clone();
    }
    document[key] = Item::Value(new_value);
}

fn update_existing(path: &Path, edit: impl FnOnce(&mut DocumentMut)) -> Result<(), ConfigError> {
    let text = fs::read_to_string(path).map_err(|source| ConfigError::Unreadable {
        path: path.to_path_buf(),
        source,
    })?;
    let mut document = parse(&text, path)?;
    edit(&mut document);
    write(path, &document)
}

impl Config {
    /// Loads the config using the process environment for `KLIPY_API_KEY`.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        Self::load_with_env(path, &|name| std::env::var(name).ok())
    }

    /// Loads the config with an injected environment, for tests.
    pub fn load_with_env(
        path: &Path,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Config, ConfigError> {
        Self::load_for_display(path, env, None)
    }

    pub(crate) fn load_for_display(
        path: &Path,
        env: &dyn Fn(&str) -> Option<String>,
        display_height: Option<f64>,
    ) -> Result<Config, ConfigError> {
        let (mut document, existed) = match fs::read_to_string(path) {
            Ok(text) => (parse(&text, path)?, true),
            Err(error) if error.kind() == ErrorKind::NotFound => (default_document(), false),
            Err(source) => {
                return Err(ConfigError::Unreadable {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };

        let changed = seed(&mut document, path, display_height)?;
        let config = read_config(&document, path, env)?;
        if !existed || changed {
            write(path, &document)?;
        }
        Ok(config)
    }
}

fn parse(text: &str, path: &Path) -> Result<DocumentMut, ConfigError> {
    text.parse::<DocumentMut>()
        .map_err(|error| ConfigError::Malformed {
            path: path.to_path_buf(),
            message: error.to_string(),
        })
}

fn write(path: &Path, document: &DocumentMut) -> Result<(), ConfigError> {
    let write = || {
        let destination = match path.canonicalize() {
            Ok(destination) => destination,
            Err(error) if error.kind() == ErrorKind::NotFound => path.to_path_buf(),
            Err(error) => return Err(error),
        };
        let parent = destination
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(document.to_string().as_bytes())?;
        file.persist(destination).map_err(|error| error.error)?;
        Ok(())
    };
    write().map_err(|source| ConfigError::Unreadable {
        path: path.to_path_buf(),
        source,
    })
}

fn empty_table(prefix: &str) -> Table {
    let mut table = Table::new();
    table.decor_mut().set_prefix(prefix);
    table
}

fn combos_item(combos: &[&str]) -> Item {
    let mut array = Array::new();
    for combo in combos {
        array.push(*combo);
    }
    value(array)
}

fn default_combos_item(combos: &[&str]) -> Item {
    match combos {
        [single] => value(*single),
        _ => combos_item(combos),
    }
}

/// A new config document before display-dependent settings are seeded.
fn default_document() -> DocumentMut {
    let mut document = DocumentMut::new();
    document["per_page"] = value(DEFAULT_PER_PAGE as i64);
    document["focus_search_on_startup"] = value(DEFAULT_FOCUS_SEARCH_ON_STARTUP);
    document["debounce_ms"] = value(i64::from(DEFAULT_DEBOUNCE_MS));

    let mut colors = empty_table("\n");
    for (role, hex) in palette::DEFAULTS {
        colors.insert(role, value(hex));
    }
    document["colors"] = Item::Table(colors);

    let mut keybinds = empty_table("\n");
    for (name, combos) in crate::keybinds::DEFAULTS {
        keybinds.insert(name, default_combos_item(combos));
    }
    document["keybinds"] = Item::Table(keybinds);

    document
}

/// Inserts every missing key/role/action and clamps `per_page`. Returns whether the document
/// changed and therefore needs writing.
fn seed(
    document: &mut DocumentMut,
    path: &Path,
    display_height: Option<f64>,
) -> Result<bool, ConfigError> {
    let mut changed = false;

    if !document.contains_key("grid_min_side") {
        if let Some((key, legacy)) = document.as_table_mut().remove_entry("grid_columns") {
            use crate::{app::WINDOW_SIZE, ui::grid};
            let columns = positive_integer(Some(&legacy), path, "grid_columns")?;
            let side = ((WINDOW_SIZE.0 - 2.0 * grid::INSET + grid::GUTTER) / columns as f32
                - grid::GUTTER) as i64;
            let mut minimum = Value::from(side.max(1));
            *minimum.decor_mut() = legacy
                .as_value()
                .expect("validated integer")
                .decor()
                .clone();
            let key =
                toml_edit::Key::new("grid_min_side").with_leaf_decor(key.leaf_decor().clone());
            document
                .as_table_mut()
                .insert_formatted(&key, Item::Value(minimum));
        } else {
            let minimum = display_height
                .filter(|height| height.is_finite() && *height > 0.0)
                .map_or(DEFAULT_GRID_MIN_SIDE, |height| {
                    (height * 250.0 / 1440.0).round().max(1.0) as u32
                });
            document["grid_min_side"] = value(i64::from(minimum));
        }
        changed = true;
    }

    match document.get("per_page") {
        None => {
            document["per_page"] = value(DEFAULT_PER_PAGE as i64);
            changed = true;
        }
        Some(item) => {
            let raw = item.as_integer().ok_or_else(|| ConfigError::InvalidValue {
                path: path.to_path_buf(),
                key: "per_page".to_string(),
                expected: "an integer",
            })?;
            let clamped = raw.clamp(MIN_PER_PAGE as i64, MAX_PER_PAGE as i64);
            if clamped != raw {
                document["per_page"] = value(clamped);
                changed = true;
            }
        }
    }

    if !document.contains_key("focus_search_on_startup") {
        document["focus_search_on_startup"] = value(DEFAULT_FOCUS_SEARCH_ON_STARTUP);
        changed = true;
    } else if document
        .get("focus_search_on_startup")
        .and_then(Item::as_bool)
        .is_none()
    {
        return Err(ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: "focus_search_on_startup".to_string(),
            expected: "a boolean",
        });
    }

    if !document.contains_key("debounce_ms") {
        document["debounce_ms"] = value(i64::from(DEFAULT_DEBOUNCE_MS));
        changed = true;
    } else {
        positive_integer(document.get("debounce_ms"), path, "debounce_ms")?;
    }

    if !document.contains_key("colors") {
        document["colors"] = Item::Table(empty_table("\n"));
        changed = true;
    }
    {
        let table = table_like_mut(document, "colors", path)?;
        for (role, hex) in palette::DEFAULTS {
            if table.get(role).is_none() {
                table.insert(role, value(hex));
                changed = true;
            }
        }
    }

    if !document.contains_key("keybinds") {
        document["keybinds"] = Item::Table(empty_table("\n"));
        changed = true;
    }
    {
        let table = table_like_mut(document, "keybinds", path)?;
        for (name, combos) in crate::keybinds::DEFAULTS {
            if table.get(name).is_none() {
                table.insert(name, default_combos_item(combos));
                changed = true;
            }
        }
    }

    Ok(changed)
}

fn table_like_mut<'a>(
    document: &'a mut DocumentMut,
    key: &str,
    path: &Path,
) -> Result<&'a mut dyn toml_edit::TableLike, ConfigError> {
    document
        .get_mut(key)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: key.to_string(),
            expected: "a table",
        })
}

fn read_config(
    document: &DocumentMut,
    path: &Path,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<Config, ConfigError> {
    let per_page = document
        .get("per_page")
        .and_then(Item::as_integer)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: "per_page".to_string(),
            expected: "an integer",
        })? as u32;

    let grid_min_side = positive_integer(document.get("grid_min_side"), path, "grid_min_side")?;

    let focus_search_on_startup = document
        .get("focus_search_on_startup")
        .and_then(Item::as_bool)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: "focus_search_on_startup".to_string(),
            expected: "a boolean",
        })?;

    let debounce_ms = positive_integer(document.get("debounce_ms"), path, "debounce_ms")?;

    let file_key = match document.get("api_key") {
        None => None,
        Some(item) => Some(
            item.as_str()
                .ok_or_else(|| ConfigError::InvalidValue {
                    path: path.to_path_buf(),
                    key: "api_key".to_string(),
                    expected: "a string",
                })?
                .to_string(),
        ),
    };
    let api_key = env("KLIPY_API_KEY")
        .filter(|value| !value.is_empty())
        .or(file_key.filter(|value| !value.trim().is_empty()));

    let library_path = match document.get("library_path") {
        None => None,
        Some(item) => Some(
            item.as_str()
                .ok_or_else(|| ConfigError::InvalidValue {
                    path: path.to_path_buf(),
                    key: "library_path".to_string(),
                    expected: "a string",
                })?
                .to_string(),
        ),
    };

    let colors = read_colors(document, path)?;
    let keybinds = read_keybinds(document, path)?;

    Ok(Config {
        api_key,
        per_page,
        grid_min_side,
        focus_search_on_startup,
        debounce_ms,
        library_path,
        colors,
        keybinds,
    })
}

fn positive_integer(item: Option<&Item>, path: &Path, key: &str) -> Result<u32, ConfigError> {
    item.and_then(Item::as_integer)
        .and_then(|number| u32::try_from(number).ok())
        .filter(|&number| number > 0)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: key.to_owned(),
            expected: "a positive 32-bit integer",
        })
}

fn read_colors(document: &DocumentMut, path: &Path) -> Result<Palette, ConfigError> {
    let table = document
        .get("colors")
        .and_then(Item::as_table_like)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: "colors".to_string(),
            expected: "a table",
        })?;

    let mut palette = Palette::default();
    for (role, default_hex) in palette::DEFAULTS {
        let item = table.get(role).ok_or_else(|| ConfigError::InvalidColour {
            path: path.to_path_buf(),
            role: role.to_string(),
            value: default_hex.to_string(),
        })?;
        let raw = item.as_str().ok_or_else(|| ConfigError::InvalidColour {
            path: path.to_path_buf(),
            role: role.to_string(),
            value: item.to_string(),
        })?;
        let color = palette::parse_hex(raw).map_err(|_| ConfigError::InvalidColour {
            path: path.to_path_buf(),
            role: role.to_string(),
            value: raw.to_string(),
        })?;
        palette.set_role(role, color);
    }
    Ok(palette)
}

fn read_keybinds(document: &DocumentMut, path: &Path) -> Result<Keybinds, ConfigError> {
    let table = document
        .get("keybinds")
        .and_then(Item::as_table_like)
        .ok_or_else(|| ConfigError::InvalidValue {
            path: path.to_path_buf(),
            key: "keybinds".to_string(),
            expected: "a table",
        })?;

    for (name, _) in table.iter() {
        if Action::from_name(name).is_none() {
            return Err(ConfigError::UnknownAction {
                path: path.to_path_buf(),
                action: name.to_string(),
            });
        }
    }

    let mut keybinds = Keybinds::empty();
    let mut seen: BTreeMap<Combo, Action> = BTreeMap::new();
    for action in Action::ALL {
        let item = table
            .get(action.name())
            .ok_or_else(|| ConfigError::InvalidValue {
                path: path.to_path_buf(),
                key: action.name().to_string(),
                expected: "a combo string or an array of them",
            })?;
        let raw = combos_from(item, action.name(), path)?;
        let mut combos = Vec::with_capacity(raw.len());
        for value in raw {
            let combo = Combo::parse(&value).map_err(|error| ConfigError::InvalidKeybinding {
                path: path.to_path_buf(),
                value: value.clone(),
                message: error.to_string(),
            })?;
            if let Some(first) = seen.get(&combo) {
                return Err(ConfigError::DuplicateBinding {
                    path: path.to_path_buf(),
                    combo: combo.render_on(Platform::Linux),
                    first: first.name().to_string(),
                    second: action.name().to_string(),
                });
            }
            seen.insert(combo.clone(), action);
            combos.push(combo);
        }
        keybinds.set(action, combos);
    }
    Ok(keybinds)
}

fn combos_from(item: &Item, key: &str, path: &Path) -> Result<Vec<String>, ConfigError> {
    if let Some(combo) = item.as_str() {
        return Ok(vec![combo.to_string()]);
    }
    if let Some(array) = item.as_array() {
        let mut combos = Vec::with_capacity(array.len());
        for value in array {
            let Value::String(combo) = value else {
                return Err(invalid_binding(key, path));
            };
            combos.push(combo.value().to_string());
        }
        return Ok(combos);
    }
    Err(invalid_binding(key, path))
}

fn invalid_binding(key: &str, path: &Path) -> ConfigError {
    ConfigError::InvalidValue {
        path: path.to_path_buf(),
        key: key.to_string(),
        expected: "a combo string or an array of them",
    }
}
