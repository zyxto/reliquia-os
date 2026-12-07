//! Motor visual nativo de Reliquia OS (`reliquia-ui`).
//!
//! Implementación completa planificada en Fase 2:
//! - Protocolo X11 (`x11rb` + `MIT-SHM`) con tracking de dirty rectangles.
//! - Layout responsive Flexbox/Grid (`taffy`) con breakpoints desde 640x480 hasta 4K.
//! - Rasterizado 2D por CPU/SIMD (`tiny-skia`), texto (`cosmic-text`) e íconos (`resvg`).

use reliquia_core::theme::{Palette, ThemeMode};

/// Breakpoint de responsividad definido en `plan.md`: debajo de 720 px la navegación colapsa.
pub const COMPACT_BREAKPOINT_PX: u32 = 720;

/// Dimensiones de viewport en píxeles lógicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub const fn is_compact(self) -> bool {
        self.width < COMPACT_BREAKPOINT_PX
    }
}

/// Configuración base de tema para el motor visual.
#[derive(Debug, Clone, Copy)]
pub struct UiContext {
    pub theme: ThemeMode,
    pub palette: Palette,
}

impl Default for UiContext {
    fn default() -> Self {
        Self::new(ThemeMode::Dark)
    }
}

impl UiContext {
    pub const fn new(theme: ThemeMode) -> Self {
        Self {
            theme,
            palette: Palette::for_mode(theme),
        }
    }
}
