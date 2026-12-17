use courvee_core::ThemeName;
use ratatui::style::Color;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub bg_alt: Color,
    pub surface: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub border: Color,
    pub border_focus: Color,
    pub selection_bg: Color,
}

impl Palette {
    pub fn from_theme(theme: ThemeName) -> Self {
        match theme {
            ThemeName::TokyoNight => Self {
                bg: Color::Rgb(26, 27, 38),
                bg_alt: Color::Rgb(22, 22, 30),
                surface: Color::Rgb(36, 40, 59),
                fg: Color::Rgb(192, 202, 245),
                fg_muted: Color::Rgb(86, 95, 137),
                accent: Color::Rgb(122, 162, 247),
                accent_alt: Color::Rgb(187, 154, 247),
                success: Color::Rgb(158, 206, 106),
                warning: Color::Rgb(224, 175, 104),
                danger: Color::Rgb(247, 118, 142),
                border: Color::Rgb(59, 66, 97),
                border_focus: Color::Rgb(125, 207, 255),
                selection_bg: Color::Rgb(46, 54, 82),
            },
            ThemeName::CatppuccinMocha => Self {
                bg: Color::Rgb(30, 30, 46),
                bg_alt: Color::Rgb(24, 24, 37),
                surface: Color::Rgb(49, 50, 68),
                fg: Color::Rgb(205, 214, 244),
                fg_muted: Color::Rgb(127, 132, 156),
                accent: Color::Rgb(137, 180, 250),
                accent_alt: Color::Rgb(203, 166, 247),
                success: Color::Rgb(166, 227, 161),
                warning: Color::Rgb(249, 226, 175),
                danger: Color::Rgb(243, 139, 168),
                border: Color::Rgb(69, 71, 90),
                border_focus: Color::Rgb(148, 226, 213),
                selection_bg: Color::Rgb(69, 71, 90),
            },
            ThemeName::Gruvbox => Self {
                bg: Color::Rgb(40, 40, 40),
                bg_alt: Color::Rgb(29, 32, 33),
                surface: Color::Rgb(60, 56, 54),
                fg: Color::Rgb(235, 219, 178),
                fg_muted: Color::Rgb(146, 131, 116),
                accent: Color::Rgb(250, 189, 47),
                accent_alt: Color::Rgb(211, 134, 155),
                success: Color::Rgb(184, 187, 38),
                warning: Color::Rgb(254, 128, 25),
                danger: Color::Rgb(251, 73, 52),
                border: Color::Rgb(80, 73, 69),
                border_focus: Color::Rgb(142, 192, 124),
                selection_bg: Color::Rgb(80, 73, 69),
            },
            ThemeName::Nord => Self {
                bg: Color::Rgb(46, 52, 64),
                bg_alt: Color::Rgb(36, 41, 51),
                surface: Color::Rgb(59, 66, 82),
                fg: Color::Rgb(236, 239, 244),
                fg_muted: Color::Rgb(129, 140, 160),
                accent: Color::Rgb(136, 192, 208),
                accent_alt: Color::Rgb(180, 142, 173),
                success: Color::Rgb(163, 190, 140),
                warning: Color::Rgb(235, 203, 139),
                danger: Color::Rgb(191, 97, 106),
                border: Color::Rgb(76, 86, 106),
                border_focus: Color::Rgb(143, 188, 187),
                selection_bg: Color::Rgb(67, 76, 94),
            },
            ThemeName::RosePine => Self {
                bg: Color::Rgb(25, 23, 36),
                bg_alt: Color::Rgb(31, 29, 46),
                surface: Color::Rgb(38, 35, 58),
                fg: Color::Rgb(224, 222, 244),
                fg_muted: Color::Rgb(110, 106, 134),
                accent: Color::Rgb(235, 188, 186),
                accent_alt: Color::Rgb(196, 167, 231),
                success: Color::Rgb(156, 207, 216),
                warning: Color::Rgb(246, 193, 119),
                danger: Color::Rgb(235, 111, 146),
                border: Color::Rgb(64, 61, 82),
                border_focus: Color::Rgb(235, 188, 186),
                selection_bg: Color::Rgb(57, 53, 82),
            },
            ThemeName::Monochrome => Self {
                bg: Color::Rgb(16, 16, 18),
                bg_alt: Color::Rgb(10, 10, 12),
                surface: Color::Rgb(30, 30, 34),
                fg: Color::Rgb(235, 235, 238),
                fg_muted: Color::Rgb(120, 120, 128),
                accent: Color::Rgb(255, 255, 255),
                accent_alt: Color::Rgb(195, 195, 205),
                success: Color::Rgb(170, 230, 170),
                warning: Color::Rgb(235, 215, 145),
                danger: Color::Rgb(240, 125, 125),
                border: Color::Rgb(62, 62, 70),
                border_focus: Color::Rgb(225, 225, 235),
                selection_bg: Color::Rgb(48, 48, 56),
            },
        }
    }

    /// Smoothly interpolate between two RGB colors for border glows & pulses.
    pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        match (a, b) {
            (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => Color::Rgb(
                (r1 as f32 + (r2 as f32 - r1 as f32) * t) as u8,
                (g1 as f32 + (g2 as f32 - g1 as f32) * t) as u8,
                (b1 as f32 + (b2 as f32 - b1 as f32) * t) as u8,
            ),
            _ => b,
        }
    }
}
