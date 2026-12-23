use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

impl Rgba {
    pub const fn hex(value: u32) -> Self {
        Self::hex_alpha(value, 1.0)
    }

    pub const fn hex_alpha(value: u32, alpha: f64) -> Self {
        Self {
            red: (value >> 16 & 0xFF) as f64 / 255.0,
            green: (value >> 8 & 0xFF) as f64 / 255.0,
            blue: (value & 0xFF) as f64 / 255.0,
            alpha,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HighlightMode {
    None,
    Color,
    Box,
    /// A highlighter stroke behind the word.
    Marker,
    /// Words brighten as they are spoken.
    Reveal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundShape {
    #[default]
    Block,
    Lines,
    Words,
}

/// Sizes assume a frame whose shorter side is 1080 and scale with the resolution.
/// The JSON form is the one the Swift app writes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub font_family: String,
    pub bold: bool,
    pub font_size: f64,
    pub uppercase: bool,
    pub text_color: Rgba,
    pub outline_color: Rgba,
    pub outline_width: f64,
    pub background_enabled: bool,
    pub background_color: Rgba,
    /// The center of the caption block: 0 is the bottom of the frame, 1 is the top.
    pub vertical_position: f64,
    pub highlight: HighlightMode,
    pub highlight_color: Rgba,
    #[serde(default)]
    pub background_shape: BackgroundShape,
    /// Strength of the soft shadow, from 0 to 1.
    #[serde(default)]
    pub shadow: f64,
    /// The center of the caption block: 0 is the left edge of the frame, 1 is the right one.
    #[serde(default = "middle")]
    pub horizontal_position: f64,
    /// Clockwise degrees around the center of the caption block.
    #[serde(default)]
    pub rotation: f64,
}

fn middle() -> f64 {
    0.5
}

impl Default for Style {
    fn default() -> Self {
        presets().swap_remove(0).style
    }
}

impl Style {
    fn placement(&self) -> [f64; 3] {
        [self.horizontal_position, self.vertical_position, self.rotation]
    }

    fn placed(mut self, [horizontal, vertical, rotation]: [f64; 3]) -> Self {
        (self.horizontal_position, self.vertical_position, self.rotation) = (horizontal, vertical, rotation);
        self
    }

    /// A placement set by hand survives a change of the preset.
    pub fn applying(&self, preset: &Preset) -> Style {
        let own = self.placement();
        if presets().iter().any(|preset| preset.style.placement() == own) {
            preset.style.clone()
        } else {
            preset.style.clone().placed(own)
        }
    }

    pub fn matches(&self, preset: &Preset) -> bool {
        *self == preset.style.clone().placed(self.placement())
    }

    /// Projects from the Swift app name macOS fonts, which are not free to distribute.
    pub fn with_open_font(mut self) -> Style {
        let open = match self.font_family.as_str() {
            "Avenir Next" => "Nunito Sans",
            "Futura" => "Jost",
            "Rockwell" => "Rokkitt",
            "Gill Sans" => "Cabin",
            "Impact" => "Anton",
            "Helvetica Neue" => "Inter",
            "Avenir Next Condensed" => "Barlow Condensed",
            "Trebuchet MS" => "Fira Sans",
            "American Typewriter" => "Courier Prime",
            "Menlo" => "JetBrains Mono",
            "Bodoni 72" => "Playfair Display",
            "Bradley Hand" => "Caveat",
            "Marker Felt" => "Shantell Sans",
            _ => return self,
        };
        self.font_family = open.to_string();
        self
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Preset {
    pub name: &'static str,
    pub style: Style,
}

pub fn presets() -> Vec<Preset> {
    use HighlightMode::*;
    let plain = |font: &str, bold: bool, size: f64, text: u32, outline: u32, width: f64, mode: HighlightMode, color: u32| Style {
        font_family: font.to_string(),
        bold,
        font_size: size,
        uppercase: false,
        text_color: Rgba::hex(text),
        outline_color: Rgba::hex(outline),
        outline_width: width,
        background_enabled: false,
        background_color: Rgba::hex_alpha(0x000000, 0.7),
        vertical_position: 0.14,
        highlight: mode,
        highlight_color: Rgba::hex(color),
        background_shape: BackgroundShape::Block,
        shadow: 0.0,
        horizontal_position: 0.5,
        rotation: 0.0,
    };
    let with_background = |style: Style, color: Rgba, shape: BackgroundShape| Style {
        background_enabled: true,
        background_color: color,
        background_shape: shape,
        ..style
    };
    vec![
        Preset { name: "Lantern", style: plain("Nunito Sans", true, 68.0, 0xFFFFFF, 0x10131A, 6.0, Color, 0xFFC53D) },
        Preset {
            name: "Neon",
            style: Style {
                uppercase: true,
                vertical_position: 0.3,
                ..plain("Jost", true, 78.0, 0xFFFFFF, 0x1B0B3B, 9.0, Box, 0xE0337B)
            },
        },
        Preset {
            name: "Paper",
            style: Style {
                vertical_position: 0.16,
                shadow: 0.35,
                ..with_background(
                    plain("Rokkitt", true, 72.0, 0x1E1B18, 0x1E1B18, 0.0, Marker, 0xFFD83D),
                    Rgba::hex(0xFBF8F1),
                    BackgroundShape::Lines,
                )
            },
        },
        Preset {
            name: "Cinema",
            style: Style {
                vertical_position: 0.11,
                shadow: 0.9,
                ..plain("Cabin", false, 64.0, 0xFFF3CF, 0x14100A, 2.5, Reveal, 0xFFF3CF)
            },
        },
        Preset {
            name: "Headline",
            style: Style {
                uppercase: true,
                vertical_position: 0.3,
                shadow: 0.5,
                ..plain("Anton", false, 88.0, 0xFFFFFF, 0x000000, 8.0, Color, 0xFFE600)
            },
        },
        Preset {
            name: "Classic",
            style: Style {
                vertical_position: 0.1,
                ..with_background(
                    plain("Inter", false, 54.0, 0xFFFFFF, 0x000000, 0.0, None, 0xFFD83D),
                    Rgba::hex_alpha(0x000000, 0.72),
                    BackgroundShape::Lines,
                )
            },
        },
        Preset {
            name: "Stickers",
            style: Style {
                uppercase: true,
                vertical_position: 0.28,
                shadow: 0.3,
                ..with_background(
                    plain("Barlow Condensed", true, 84.0, 0xFFFFFF, 0x17181C, 0.0, Box, 0xFF4B33),
                    Rgba::hex(0x17181C),
                    BackgroundShape::Words,
                )
            },
        },
        Preset {
            name: "Bubble",
            style: Style {
                vertical_position: 0.18,
                shadow: 0.4,
                ..with_background(
                    plain("Fira Sans", true, 58.0, 0xFFFFFF, 0x0B4FD6, 0.0, Color, 0xFFE873),
                    Rgba::hex(0x1F6FF2),
                    BackgroundShape::Block,
                )
            },
        },
        Preset {
            name: "News",
            style: Style {
                uppercase: true,
                vertical_position: 0.12,
                ..with_background(
                    plain("PT Sans Narrow", true, 72.0, 0xFFFFFF, 0xB3121D, 0.0, Box, 0x14213D),
                    Rgba::hex(0xB3121D),
                    BackgroundShape::Lines,
                )
            },
        },
        Preset {
            name: "Typewriter",
            style: Style {
                vertical_position: 0.15,
                shadow: 0.35,
                ..with_background(
                    plain("Courier Prime", false, 60.0, 0x2B2622, 0x2B2622, 0.0, Color, 0xB3261E),
                    Rgba::hex(0xEFE3C8),
                    BackgroundShape::Words,
                )
            },
        },
        Preset {
            name: "Terminal",
            style: Style {
                vertical_position: 0.15,
                ..with_background(
                    plain("JetBrains Mono", true, 52.0, 0x5CFF8A, 0x07130B, 0.0, Reveal, 0x5CFF8A),
                    Rgba::hex_alpha(0x07130B, 0.9),
                    BackgroundShape::Block,
                )
            },
        },
        Preset {
            name: "Magazine",
            style: Style {
                vertical_position: 0.2,
                shadow: 1.0,
                ..plain("Playfair Display", true, 76.0, 0xFFFFFF, 0x1A0F14, 3.5, Marker, 0xC2185B)
            },
        },
        Preset {
            name: "Handwriting",
            style: Style {
                vertical_position: 0.2,
                shadow: 0.6,
                ..plain("Caveat", true, 96.0, 0xFFFFFF, 0x20303A, 4.0, Color, 0x8DE8FF)
            },
        },
        Preset {
            name: "Candy",
            style: Style {
                vertical_position: 0.3,
                shadow: 0.5,
                ..plain("Shantell Sans", true, 76.0, 0xF0358B, 0xFFFFFF, 9.0, Color, 0x0087C9)
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_keeps_the_placement_set_by_hand() {
        let presets = presets();
        let moved = Style { horizontal_position: 0.2, rotation: 15.0, ..Style::default() };
        let neon = moved.applying(&presets[1]);
        assert_eq!((neon.horizontal_position, neon.rotation), (0.2, 15.0));
        assert!(neon.matches(&presets[1]) && !neon.matches(&presets[0]));
        assert_eq!(Style::default().applying(&presets[1]), presets[1].style);
    }
}
