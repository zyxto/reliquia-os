//! Eventos de entrada, ya independientes de X11.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Middle,
    Secondary,
}

/// Selección X11 destino u origen del portapapeles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardTarget {
    /// Portapapeles explícito (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`).
    Clipboard,
    /// Selección primaria X11 (selección de texto / clic central).
    Primary,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
    /// Tecla imprimible (ya traducida según la distribución de teclado).
    Char(char),
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    /// Texto a insertar, si la tecla produce texto (incluye letras compuestas: «á», «ñ»).
    pub text: Option<String>,
    pub mods: Modifiers,
}

impl KeyEvent {
    pub fn new(key: Key) -> Self {
        Self { key, text: None, mods: Modifiers::default() }
    }

    pub fn char(c: char) -> Self {
        Self { key: Key::Char(c), text: Some(c.to_string()), mods: Modifiers::default() }
    }

    pub fn with_mods(mut self, mods: Modifiers) -> Self {
        self.mods = mods;
        self
    }
}

/// Lo que recibe un widget en [`crate::widget::Widget::event`]. Coordenadas lógicas de ventana.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    PointerEnter,
    PointerLeave,
    PointerMove { x: f32, y: f32 },
    PointerDown { x: f32, y: f32, button: PointerButton },
    PointerUp { x: f32, y: f32, button: PointerButton },
    /// Rueda o *touchpad*, en píxeles lógicos (positivo = hacia abajo/derecha).
    Scroll { x: f32, y: f32, dx: f32, dy: f32 },
    Key(KeyEvent),
    /// Texto recibido del portapapeles tras un pedido del widget.
    Paste(String),
    FocusIn,
    FocusOut,
}

/// Forma del puntero que pide el widget bajo el cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Default,
    Text,
    Pointer,
}
