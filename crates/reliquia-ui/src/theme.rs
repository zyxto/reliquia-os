//! Tema: paleta semántica + medidas + tipografía, tal como están en FigCraft.
//!
//! Los widgets no guardan colores sino **tokens** ([`Tok`]), igual que las capas del
//! diseño están ligadas a variables: cambiar de modo re-tiñe todo sin reconstruir.

use reliquia_core::theme::{Color, Palette, ThemeMode};

use crate::text::TextStyle;

/// Token de color: una variable de la colección «Tema».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tok {
    Canvas,
    Surface,
    Subtle,
    Hover,
    Border,
    BorderStrong,
    Text,
    TextSecondary,
    TextTertiary,
    Ink,
    InkHover,
    InkText,
    Copper,
    CopperText,
    CopperSubtle,
    CopperStrong,
    Danger,
    DangerText,
    DangerSubtle,
    Success,
    SuccessSubtle,
    Knob,
    Shadow,
    /// Velo detrás de un diálogo modal (derivado: no es una superficie).
    Scrim,
    /// Color literal, para casos que no son del sistema (vista previa de un fondo, etc.).
    Fixed(Color),
}

/// Medidas del sistema (px lógicos). Ver la hoja «Componentes» del diseño.
pub mod metrics {
    /// Alto de botones y campos.
    pub const CONTROL_H: f32 = 32.0;
    /// Alto de botón chico (acciones dentro de notificaciones).
    pub const CONTROL_H_SMALL: f32 = 28.0;
    /// Alto de fila de lista: fijo para que la lista virtual no mida texto.
    pub const ROW_H: f32 = 36.0;
    pub const TAB_H: f32 = 36.0;
    pub const SEGMENT_H: f32 = 28.0;
    pub const ICON: f32 = 16.0;

    pub const RADIUS_SM: f32 = 4.0;
    pub const RADIUS_MD: f32 = 6.0;
    pub const RADIUS_LG: f32 = 8.0;
    pub const RADIUS_XL: f32 = 10.0;

    pub const BUTTON_PAD_X: f32 = 14.0;
    pub const FIELD_PAD_X: f32 = 10.0;

    /// Anillo de foco de botones: cobre a 4 px, superficie a 2 px.
    pub const FOCUS_OUTER: f32 = 4.0;
    pub const FOCUS_INNER: f32 = 2.0;
    /// Anillo de foco de campos: `cobre/sutil` a 3 px.
    pub const FIELD_RING: f32 = 3.0;

    /// La única sombra: y = 6, desenfoque 20.
    pub const SHADOW_Y: f32 = 6.0;
    pub const SHADOW_BLUR: f32 = 20.0;

    /// Barra de desplazamiento: 4 px, 6 px con el puntero encima.
    pub const SCROLLBAR: f32 = 4.0;
    pub const SCROLLBAR_HOVER: f32 = 6.0;
}

/// Escala tipográfica: 12, 13, 14, 16 y 24 px (24 solo para títulos de documento).
pub mod type_scale {
    use super::TextStyle;

    /// Texto de controles y cuerpo.
    pub const BODY: TextStyle = TextStyle::new(13.0, 16.0, 400);
    /// Párrafos (descripción de diálogo, cuerpo de notificación).
    pub const PARAGRAPH: TextStyle = TextStyle::new(13.0, 18.0, 400);
    /// Etiquetas de botón, pestañas, segmentos.
    pub const LABEL: TextStyle = TextStyle::new(13.0, 16.0, 500);
    /// Título de notificación o de sección.
    pub const STRONG: TextStyle = TextStyle::new(13.0, 18.0, 600);
    /// Metadatos, ayudas y etiquetas chicas.
    pub const SMALL: TextStyle = TextStyle::new(12.0, 16.0, 400);
    pub const SMALL_STRONG: TextStyle = TextStyle::new(12.0, 16.0, 500);
    pub const SUBTITLE: TextStyle = TextStyle::new(14.0, 20.0, 600);
    /// Título de diálogo.
    pub const TITLE: TextStyle = TextStyle::new(16.0, 22.0, 600);
    /// Título de documento.
    pub const HEADING: TextStyle = TextStyle::new(24.0, 30.0, 600);
    /// Datos: rutas, IPs, identificadores de Polkit.
    pub const MONO: TextStyle = TextStyle::mono(12.0, 16.0);
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub mode: ThemeMode,
    pub palette: Palette,
}

impl Theme {
    pub const fn new(mode: ThemeMode) -> Self {
        Self { mode, palette: Palette::for_mode(mode) }
    }

    pub fn color(&self, tok: Tok) -> Color {
        let p = &self.palette;
        match tok {
            Tok::Canvas => p.canvas,
            Tok::Surface => p.surface,
            Tok::Subtle => p.subtle,
            Tok::Hover => p.hover,
            Tok::Border => p.border,
            Tok::BorderStrong => p.border_strong,
            Tok::Text => p.text,
            Tok::TextSecondary => p.text_secondary,
            Tok::TextTertiary => p.text_tertiary,
            Tok::Ink => p.ink,
            Tok::InkHover => p.ink_hover,
            Tok::InkText => p.ink_text,
            Tok::Copper => p.copper,
            Tok::CopperText => p.copper_text,
            Tok::CopperSubtle => p.copper_subtle,
            Tok::CopperStrong => p.copper_strong,
            Tok::Danger => p.danger,
            Tok::DangerText => p.danger_text,
            Tok::DangerSubtle => p.danger_subtle,
            Tok::Success => p.success,
            Tok::SuccessSubtle => p.success_subtle,
            Tok::Knob => p.knob,
            Tok::Shadow => p.shadow,
            Tok::Scrim => match self.mode {
                ThemeMode::Light => Color::rgba(0x1A, 0x19, 0x17, 0x52),
                ThemeMode::Dark => Color::rgba(0, 0, 0, 0x8C),
            },
            Tok::Fixed(c) => c,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::new(ThemeMode::Light)
    }
}
