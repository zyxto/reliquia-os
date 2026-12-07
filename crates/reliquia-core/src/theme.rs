//! Paletas de color unificadas (Claro y Oscuro) para todo el stack de Reliquia OS.
//!
//! Es la única fuente de verdad de color: `ReliquiaWM`, `reliquia-ui` y el futuro
//! generador de temas GTK/Qt leen de acá. Los valores salen de las variables de la
//! colección «Tema» del diseño en FigCraft (`reliquia-ui.figcraft`); el comentario
//! de cada campo dice qué variable del diseño representa.
//!
//! Reglas del sistema visual que estas paletas sostienen:
//! - La **tinta** es para acciones (botón primario, foco del teclado sobre texto).
//! - El **cobre** es para estados: encendido, elegido, activo, foco.
//! - Hay **una sola sombra** (`shadow`), y solo la usan las superficies que flotan.

/// Color RGBA de 8 bits por canal, sin premultiplicar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// `0xRRGGBB`, opaco.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    /// `0xRRGGBBAA`.
    pub const fn hexa(rgba: u32) -> Self {
        Self::rgba((rgba >> 24) as u8, (rgba >> 16) as u8, (rgba >> 8) as u8, rgba as u8)
    }

    /// Mismo color con otra opacidad (0–255).
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// `#RRGGBB` o `#RRGGBBAA` (si no es opaco), para generar CSS o depurar.
    pub fn to_css_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    Light,
    Dark,
}

impl ThemeMode {
    pub const fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    /// Acepta los nombres del diseño (`claro`/`oscuro`) y los ingleses.
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "claro" | "light" => Some(Self::Light),
            "oscuro" | "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Paleta semántica compartida por `ReliquiaWM`, `reliquia-ui` y el generador GTK/Qt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// `fondo/lienzo`: fondo de ventana.
    pub canvas: Color,
    /// `fondo/superficie`: tarjetas, campos, diálogos, popovers.
    pub surface: Color,
    /// `fondo/sutil`: pie de diálogo, segmentos, campos deshabilitados.
    pub subtle: Color,
    /// `fondo/hover`: fila o botón bajo el puntero.
    pub hover: Color,
    /// `borde/normal`: separadores y bordes de superficies.
    pub border: Color,
    /// `borde/fuerte`: bordes de controles (campos, casillas, botón secundario).
    pub border_strong: Color,
    /// `texto/principal`.
    pub text: Color,
    /// `texto/secundario`: descripciones.
    pub text_secondary: Color,
    /// `texto/terciario`: marcadores de posición, metadatos.
    pub text_tertiary: Color,
    /// `tinta/normal`: fondo del botón primario.
    pub ink: Color,
    /// `tinta/hover`.
    pub ink_hover: Color,
    /// `tinta/texto`: texto sobre tinta.
    pub ink_text: Color,
    /// `cobre/normal`: estados activos, foco, interruptor encendido.
    pub copper: Color,
    /// `cobre/texto`: texto o ícono sobre cobre.
    pub copper_text: Color,
    /// `cobre/sutil`: fila seleccionada, anillo de foco de campos.
    pub copper_subtle: Color,
    /// `cobre/fuerte`: texto cobre sobre `cobre/sutil`.
    pub copper_strong: Color,
    /// `peligro/normal`.
    pub danger: Color,
    /// `peligro/texto`.
    pub danger_text: Color,
    /// `peligro/sutil`.
    pub danger_subtle: Color,
    /// `exito/normal`.
    pub success: Color,
    /// `exito/sutil`.
    pub success_subtle: Color,
    /// `control/perilla`: perilla del interruptor y manija del deslizador.
    pub knob: Color,
    /// `sombra`: la única sombra del sistema.
    pub shadow: Color,
}

impl Palette {
    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::LIGHT,
            ThemeMode::Dark => Self::DARK,
        }
    }

    /// Modo «Claro» de la colección «Tema».
    pub const LIGHT: Self = Self {
        canvas: Color::hex(0xF7F6F3),
        surface: Color::hex(0xFFFFFF),
        subtle: Color::hex(0xF1EFEB),
        hover: Color::hex(0xE9E6E1),
        border: Color::hex(0xE2DFD9),
        border_strong: Color::hex(0xC4C0B8),
        text: Color::hex(0x1A1917),
        text_secondary: Color::hex(0x4F4B44),
        text_tertiary: Color::hex(0x6D685F),
        ink: Color::hex(0x1A1917),
        ink_hover: Color::hex(0x35332F),
        ink_text: Color::hex(0xFFFFFF),
        copper: Color::hex(0xB4540C),
        copper_text: Color::hex(0xFFFFFF),
        copper_subtle: Color::hex(0xFAEBDD),
        copper_strong: Color::hex(0x8A3D06),
        danger: Color::hex(0xB42318),
        danger_text: Color::hex(0xFFFFFF),
        danger_subtle: Color::hex(0xFCEBE9),
        success: Color::hex(0x2D7A4B),
        success_subtle: Color::hex(0xE4F2E9),
        knob: Color::hex(0xFFFFFF),
        shadow: Color::hexa(0x1A19171F),
    };

    /// Modo «Oscuro» de la colección «Tema».
    pub const DARK: Self = Self {
        canvas: Color::hex(0x111110),
        surface: Color::hex(0x1A1918),
        subtle: Color::hex(0x222120),
        hover: Color::hex(0x2B2A27),
        border: Color::hex(0x2F2E2B),
        border_strong: Color::hex(0x4A4843),
        text: Color::hex(0xEEECE8),
        text_secondary: Color::hex(0xA9A59D),
        text_tertiary: Color::hex(0x8E8981),
        ink: Color::hex(0xEEECE8),
        ink_hover: Color::hex(0xD4D1CA),
        ink_text: Color::hex(0x111110),
        copper: Color::hex(0xEE9D4E),
        copper_text: Color::hex(0x1C1105),
        copper_subtle: Color::hex(0x36251A),
        copper_strong: Color::hex(0xF5B57A),
        danger: Color::hex(0xF27A6F),
        danger_text: Color::hex(0x1E0907),
        danger_subtle: Color::hex(0x3A1C19),
        success: Color::hex(0x62C98C),
        success_subtle: Color::hex(0x17301F),
        knob: Color::hex(0xEEECE8),
        shadow: Color::hexa(0x00000066),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Luminancia relativa WCAG 2.x.
    fn luminance(c: Color) -> f64 {
        fn ch(v: u8) -> f64 {
            let s = f64::from(v) / 255.0;
            if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn hex_constructors() {
        assert_eq!(Color::hex(0xB4540C), Color::rgb(0xB4, 0x54, 0x0C));
        assert_eq!(Color::hexa(0x1A19171F), Color::rgba(0x1A, 0x19, 0x17, 0x1F));
        assert_eq!(Color::hex(0xB4540C).to_css_hex(), "#B4540C");
        assert_eq!(Color::hexa(0x00000066).to_css_hex(), "#00000066");
    }

    #[test]
    fn parse_mode_names() {
        assert_eq!(ThemeMode::parse("Oscuro"), Some(ThemeMode::Dark));
        assert_eq!(ThemeMode::parse("light"), Some(ThemeMode::Light));
        assert_eq!(ThemeMode::parse("sepia"), None);
        assert_eq!(ThemeMode::Light.toggled(), ThemeMode::Dark);
    }

    /// El texto de cuerpo cumple WCAG AA (4.5:1) sobre lienzo y superficie en ambos modos.
    #[test]
    fn body_text_meets_wcag_aa() {
        for p in [Palette::LIGHT, Palette::DARK] {
            for bg in [p.canvas, p.surface, p.subtle] {
                assert!(contrast(p.text, bg) >= 4.5);
                assert!(contrast(p.text_secondary, bg) >= 4.5);
                assert!(contrast(p.text_tertiary, bg) >= 4.5, "terciario {:?}", bg);
            }
            assert!(contrast(p.ink_text, p.ink) >= 4.5);
            assert!(contrast(p.copper_text, p.copper) >= 4.5);
            assert!(contrast(p.copper_strong, p.copper_subtle) >= 4.5);
            assert!(contrast(p.danger, p.surface) >= 4.5);
        }
    }
}
