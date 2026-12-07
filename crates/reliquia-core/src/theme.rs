//! Paletas de color unificadas (Claro y Oscuro) para todo el stack de Reliquia OS.

/// Color RGBA de 8 bits por canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Light,
    Dark,
}

/// Paleta semántica compartida por `ReliquiaWM`, `reliquia-ui` y el generador GTK/Qt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: Color,
    pub surface: Color,
    pub surface_elevated: Color,
    pub border: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
}

impl Palette {
    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::LIGHT,
            ThemeMode::Dark => Self::DARK,
        }
    }

    pub const LIGHT: Self = Self {
        background: Color::rgb(244, 246, 248),
        surface: Color::rgb(255, 255, 255),
        surface_elevated: Color::rgb(236, 240, 245),
        border: Color::rgb(208, 215, 222),
        text_primary: Color::rgb(26, 32, 44),
        text_secondary: Color::rgb(87, 96, 106),
        accent: Color::rgb(37, 99, 235),
        accent_text: Color::rgb(255, 255, 255),
        success: Color::rgb(22, 163, 74),
        warning: Color::rgb(217, 119, 6),
        danger: Color::rgb(220, 38, 38),
    };

    pub const DARK: Self = Self {
        background: Color::rgb(18, 21, 26),
        surface: Color::rgb(26, 30, 38),
        surface_elevated: Color::rgb(35, 41, 52),
        border: Color::rgb(54, 62, 76),
        text_primary: Color::rgb(238, 242, 246),
        text_secondary: Color::rgb(152, 162, 179),
        accent: Color::rgb(96, 165, 250),
        accent_text: Color::rgb(15, 23, 42),
        success: Color::rgb(74, 222, 128),
        warning: Color::rgb(251, 191, 36),
        danger: Color::rgb(248, 113, 113),
    };
}
