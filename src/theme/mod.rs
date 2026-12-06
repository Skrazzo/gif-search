//! Colour roles used by views, and the corner radius they share. Raw colour values live only
//! in [`palette`].

pub mod palette;

use rune::Color;

/// The corner radius of every box: grid cells, buttons, inputs, the modal and the drop zone.
pub const RADIUS: f32 = 8.0;

/// Every colour the UI paints, resolved from the config file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub danger: Color,
    pub border: Color,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            background: palette::default_for("background").expect("known role"),
            surface: palette::default_for("surface").expect("known role"),
            text: palette::default_for("text").expect("known role"),
            muted: palette::default_for("muted").expect("known role"),
            accent: palette::default_for("accent").expect("known role"),
            danger: palette::default_for("danger").expect("known role"),
            border: palette::default_for("border").expect("known role"),
        }
    }
}

impl Palette {
    /// The colour for a role, or `None` if the role name is unknown.
    pub fn role(&self, role: &str) -> Option<Color> {
        match role {
            "background" => Some(self.background),
            "surface" => Some(self.surface),
            "text" => Some(self.text),
            "muted" => Some(self.muted),
            "accent" => Some(self.accent),
            "danger" => Some(self.danger),
            "border" => Some(self.border),
            _ => None,
        }
    }

    /// Replaces a role's colour; returns `false` for an unknown role.
    pub fn set_role(&mut self, role: &str, color: Color) -> bool {
        match role {
            "background" => self.background = color,
            "surface" => self.surface = color,
            "text" => self.text = color,
            "muted" => self.muted = color,
            "accent" => self.accent = color,
            "danger" => self.danger = color,
            "border" => self.border = color,
            _ => return false,
        }
        true
    }
}
