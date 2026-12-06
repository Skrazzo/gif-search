//! Configurable keyboard actions, combos, matching and platform rendering.

use std::collections::BTreeMap;

use rune::{Key, KeyEvent};

/// Every configurable action from the spec.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    Copy,
    CopyOnce,
    CopyImage,
    CopyImageOnce,
    Delete,
    Rename,
    Import,
    FocusSearch,
    Quit,
}

impl Action {
    pub const ALL: [Action; 13] = [
        Action::MoveLeft,
        Action::MoveRight,
        Action::MoveUp,
        Action::MoveDown,
        Action::Copy,
        Action::CopyOnce,
        Action::CopyImage,
        Action::CopyImageOnce,
        Action::Delete,
        Action::Rename,
        Action::Import,
        Action::FocusSearch,
        Action::Quit,
    ];

    /// The name used in the `[keybinds]` table.
    pub fn name(self) -> &'static str {
        match self {
            Action::MoveLeft => "move_left",
            Action::MoveRight => "move_right",
            Action::MoveUp => "move_up",
            Action::MoveDown => "move_down",
            Action::Copy => "copy",
            Action::CopyOnce => "copy_once",
            Action::CopyImage => "copy_image",
            Action::CopyImageOnce => "copy_image_once",
            Action::Delete => "delete",
            Action::Rename => "rename",
            Action::Import => "import",
            Action::FocusSearch => "focus_search",
            Action::Quit => "quit",
        }
    }

    pub fn from_name(name: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// Default combos, exactly as the spec table, in written order.
pub const DEFAULTS: &[(&str, &[&str])] = &[
    ("move_left", &["h", "left"]),
    ("move_right", &["l", "right"]),
    ("move_up", &["k", "up"]),
    ("move_down", &["j", "down"]),
    ("copy", &["enter"]),
    ("copy_once", &["ctrl+enter"]),
    ("copy_image", &["shift+enter"]),
    ("copy_image_once", &["ctrl+shift+enter"]),
    ("delete", &["ctrl+d"]),
    ("rename", &["ctrl+r"]),
    ("import", &["ctrl+i"]),
    ("focus_search", &["/"]),
    ("quit", &["esc"]),
];

/// The platforms whose key hints the UI renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Mac,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Linux
        }
    }
}

/// A key in a combo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ComboKey {
    Text(char),
    Enter,
    Escape,
    Left,
    Right,
    Up,
    Down,
}

impl ComboKey {
    fn parse(raw: &str) -> Result<ComboKey, ComboError> {
        match raw {
            "enter" => Ok(ComboKey::Enter),
            "esc" => Ok(ComboKey::Escape),
            "left" => Ok(ComboKey::Left),
            "right" => Ok(ComboKey::Right),
            "up" => Ok(ComboKey::Up),
            "down" => Ok(ComboKey::Down),
            _ => {
                let mut chars = raw.chars();
                // A named key's Mac glyph as a text key would render the same as the named key.
                let glyph = [
                    Self::Enter,
                    Self::Escape,
                    Self::Left,
                    Self::Right,
                    Self::Up,
                    Self::Down,
                ]
                .into_iter()
                .any(|named| mac_key_label(named) == raw);
                match (chars.next(), chars.next()) {
                    (Some(c), None) if !glyph => Ok(ComboKey::Text(c.to_ascii_lowercase())),
                    _ => Err(ComboError::UnknownKey(raw.to_string())),
                }
            }
        }
    }

    fn matches(self, key: &Key) -> bool {
        match (self, key) {
            (ComboKey::Text(expected), Key::Text(typed)) => {
                typed.eq_ignore_ascii_case(&expected.to_string())
            }
            (ComboKey::Text(expected), Key::Command(typed)) => {
                typed.eq_ignore_ascii_case(&expected)
            }
            (ComboKey::Enter, Key::Enter) => true,
            (ComboKey::Escape, Key::Escape) => true,
            (ComboKey::Left, Key::Left) => true,
            (ComboKey::Right, Key::Right) => true,
            (ComboKey::Up, Key::Up) => true,
            (ComboKey::Down, Key::Down) => true,
            _ => false,
        }
    }
}

/// A parsed key combination.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Combo {
    pub ctrl: bool,
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: ComboKey,
}

pub const SETTINGS_SHORTCUT: Combo = Combo {
    ctrl: true,
    cmd: false,
    shift: false,
    alt: false,
    key: ComboKey::Text(','),
};

pub const SHORTCUTS_SHORTCUT: Combo = Combo {
    key: ComboKey::Text('?'),
    ..SETTINGS_SHORTCUT
};

impl Combo {
    /// Parses `modifier+…+key`, e.g. `ctrl+shift+enter`.
    pub fn parse(input: &str) -> Result<Combo, ComboError> {
        let parts: Vec<&str> = input.split('+').collect();
        let (modifiers, key) = parts.split_at(parts.len().saturating_sub(1));
        let mut combo = Combo {
            ctrl: false,
            cmd: false,
            shift: false,
            alt: false,
            key: ComboKey::parse(key[0])?,
        };

        for modifier in modifiers {
            let slot = match *modifier {
                "ctrl" => &mut combo.ctrl,
                "cmd" => &mut combo.cmd,
                "shift" => &mut combo.shift,
                "alt" => &mut combo.alt,
                other => {
                    return Err(ComboError::UnknownModifier(other.to_string()));
                }
            };
            if *slot {
                return Err(ComboError::RepeatedModifier((*modifier).to_string()));
            }
            *slot = true;
        }

        Ok(combo)
    }

    /// Whether this key event is exactly this combo.
    ///
    /// Off macOS Rune reports Ctrl as both `ctrl` and `cmd`; `ctrl` combos accept that, because
    /// the spec's defaults are Ctrl-based on every platform. On macOS Cmd must match exactly, so
    /// `cmd+d` never fires on a plain `d`.
    pub fn matches(&self, event: &KeyEvent) -> bool {
        self.matches_on(event, Platform::current())
    }

    /// [`Combo::matches`] for an explicit platform (tests).
    pub fn matches_on(&self, event: &KeyEvent, platform: Platform) -> bool {
        let mac = platform == Platform::Mac;
        let ctrl = if mac {
            event.mods.ctrl
        } else {
            event.mods.ctrl || event.mods.cmd
        };
        // Off macOS a `cmd` combo can never match: Ctrl already reports as `cmd` there.
        let cmd_ok = if mac {
            self.cmd == event.mods.cmd
        } else {
            !self.cmd
        };

        self.ctrl == ctrl
            && cmd_ok
            && self.shift == event.mods.shift
            && self.alt == event.mods.alt
            && self.key.matches(&event.key)
    }

    /// Renders for this platform.
    pub fn render(&self) -> String {
        self.render_on(Platform::current())
    }

    /// Renders for an explicit platform (tests, and hints for the config file).
    pub fn render_on(&self, platform: Platform) -> String {
        match platform {
            Platform::Linux => {
                let mut parts = Vec::new();
                if self.ctrl {
                    parts.push("Ctrl".to_string());
                }
                if self.cmd {
                    parts.push("Cmd".to_string());
                }
                if self.alt {
                    parts.push("Alt".to_string());
                }
                if self.shift {
                    parts.push("Shift".to_string());
                }
                parts.push(linux_key_label(self.key));
                parts.join("+")
            }
            Platform::Mac => {
                let mut out = String::new();
                if self.ctrl {
                    out.push('⌃');
                }
                if self.alt {
                    out.push('⌥');
                }
                if self.shift {
                    out.push('⇧');
                }
                if self.cmd {
                    out.push('⌘');
                }
                out.push_str(&mac_key_label(self.key));
                out
            }
        }
    }
}

fn linux_key_label(key: ComboKey) -> String {
    match key {
        ComboKey::Text(c) => c.to_ascii_uppercase().to_string(),
        ComboKey::Enter => "Enter".to_string(),
        ComboKey::Escape => "Esc".to_string(),
        ComboKey::Left => "Left".to_string(),
        ComboKey::Right => "Right".to_string(),
        ComboKey::Up => "Up".to_string(),
        ComboKey::Down => "Down".to_string(),
    }
}

fn mac_key_label(key: ComboKey) -> String {
    match key {
        ComboKey::Text(c) => c.to_ascii_uppercase().to_string(),
        ComboKey::Enter => "↵".to_string(),
        ComboKey::Escape => "⎋".to_string(),
        ComboKey::Left => "←".to_string(),
        ComboKey::Right => "→".to_string(),
        ComboKey::Up => "↑".to_string(),
        ComboKey::Down => "↓".to_string(),
    }
}

/// Why a combo string could not be parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComboError {
    UnknownModifier(String),
    UnknownKey(String),
    RepeatedModifier(String),
}

impl std::fmt::Display for ComboError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ComboError::UnknownModifier(token) => write!(f, "unknown modifier {token:?}"),
            ComboError::UnknownKey(token) => write!(f, "unknown key {token:?}"),
            ComboError::RepeatedModifier(token) => write!(f, "repeated modifier {token:?}"),
        }
    }
}

impl std::error::Error for ComboError {}

/// Action to parsed combos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keybinds {
    map: BTreeMap<Action, Vec<Combo>>,
}

impl Default for Keybinds {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        for (name, combos) in DEFAULTS {
            let action = Action::from_name(name).expect("default action names are valid");
            let combos = combos
                .iter()
                .map(|combo| Combo::parse(combo).expect("default combos are valid"))
                .collect();
            map.insert(action, combos);
        }
        Self { map }
    }
}

impl Keybinds {
    /// An empty map, for config parsing to fill.
    pub fn empty() -> Self {
        Self {
            map: BTreeMap::new(),
        }
    }

    pub fn get(&self, action: Action) -> &[Combo] {
        self.map.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn set(&mut self, action: Action, combos: Vec<Combo>) {
        self.map.insert(action, combos);
    }

    /// Actions in config-table order.
    pub fn iter(&self) -> impl Iterator<Item = (&Action, &Vec<Combo>)> {
        self.map.iter()
    }
}
