//! The single source of colour literals: role defaults and the `#rrggbb` parser.
//!
//! Every other module must go through [`crate::theme::Palette`]; the colour linter enforces
//! that this is the only file allowed to mention colour values.

use rune::Color;

/// Role name and default value, in the order they are written to the config file.
pub const DEFAULTS: [(&str, &str); 7] = [
    ("background", "#1e1e2e"),
    ("surface", "#313244"),
    ("text", "#cdd6f4"),
    ("muted", "#6c7086"),
    ("accent", "#89b4fa"),
    ("danger", "#f38ba8"),
    ("border", "#313244"),
];

/// A colour value that is not exactly `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HexError {
    pub value: String,
}

impl std::fmt::Display for HexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "expected #rrggbb, got {:?}", self.value)
    }
}

impl std::error::Error for HexError {}

/// Parses exactly `#rrggbb` (lower or upper case) into Rune's linear colour.
pub fn parse_hex(value: &str) -> Result<Color, HexError> {
    let digits = value.strip_prefix('#');
    let valid =
        matches!(digits, Some(d) if d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid {
        return Err(HexError {
            value: value.to_string(),
        });
    }
    rune::color::hex(value).ok_or_else(|| HexError {
        value: value.to_string(),
    })
}

/// The default for a role, or `None` for an unknown role.
pub fn default_for(role: &str) -> Option<Color> {
    DEFAULTS
        .iter()
        .find(|(name, _)| *name == role)
        .map(|(_, hex)| parse_hex(hex).expect("palette defaults are valid"))
}

/// `#rrggbb` for a colour, lowercase.
pub fn to_hex(color: Color) -> String {
    color.hex()[..7].to_ascii_lowercase()
}

/// The sRGB channels of a colour as bytes.
pub fn to_rgb8(color: Color) -> (u8, u8, u8) {
    let hex = to_hex(color);
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex from Color");
    (channel(1), channel(3), channel(5))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configured hex survives the trip through Rune's linear colour, so the config, the hints
    /// and `to_rgb8` all see the value the user wrote. Rune decodes and encodes each channel on
    /// its own with one function (`rune::color::hex`, `Color::hex`), so every byte value in every
    /// position is the whole domain: this is exhaustive, not a sample.
    #[test]
    fn every_hex_colour_round_trips() {
        for value in 0..=255u32 {
            for shift in [16, 8, 0] {
                let hex = format!("#{:06x}", value << shift);
                assert_eq!(to_hex(parse_hex(&hex).unwrap()), hex);
            }
        }
    }
}
