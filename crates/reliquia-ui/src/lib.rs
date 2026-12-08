//! Motor visual nativo de Reliquia OS (`reliquia-ui`).
//!
//! - **X11** con `x11rb`: el búfer de la ventana es un segmento MIT-SHM (memfd) que
//!   `tiny-skia` pinta directo y Xorg lee sin copia ([`backend`]).
//! - **Layout** Flexbox/Grid con `taffy` y breakpoint a 720 px ([`Ui::set_responsive`]).
//! - **Pintado** solo de rectángulos sucios; nada se redibuja si nada cambió.
//! - **Texto** con `cosmic-text` (Albert Sans embebida), **íconos** SVG con `resvg`.
//! - **Bucle** sobre `epoll` (`polling`): 0 % de CPU en reposo, sin `tokio`.
//!
//! Los colores, medidas y tipografía salen del diseño en FigCraft (`reliquia-ui.figcraft`).

pub mod app;
pub mod backend;
pub mod compose;
pub mod demo;
pub mod event;
pub mod geom;
pub mod icons;
pub mod layout;
pub mod paint;
pub mod text;
pub mod theme;
mod ui;
pub mod widget;
pub mod widgets;

pub use app::{App, WindowConfig, render_headless, run};
pub use event::{ClipboardTarget, CursorShape, Event, Key, KeyEvent, Modifiers, PointerButton};
pub use geom::{IRect, Rect};
pub use icons::Icon;
pub use reliquia_core::theme::{Color, Palette, ThemeMode};
pub use theme::{Theme, Tok};
pub use ui::{FrameStats, OverlayKind, Ui};
pub use widget::{Action, ActionKind, ClipboardOp, Id, State, Widget};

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
