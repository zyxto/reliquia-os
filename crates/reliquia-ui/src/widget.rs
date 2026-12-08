//! El contrato de un widget y los contextos que recibe.

use std::any::Any;

use taffy::{AvailableSpace, Size, Style};

use crate::event::{ClipboardTarget, CursorShape, Event, Modifiers};
use crate::geom::Rect;
use crate::paint::PaintCx;
use crate::text::TextSystem;
use crate::theme::Theme;

/// Identificador de un nodo del árbol (un widget).
pub type Id = taffy::NodeId;

/// Qué pasó, para que la aplicación reaccione. Se leen con [`crate::Ui::take_actions`].
#[derive(Debug, Clone, PartialEq)]
pub enum ActionKind {
    /// Botón, fila o ícono activado (clic, Enter o Espacio).
    Clicked,
    /// Casilla, interruptor u opción cambiada.
    Toggled(bool),
    /// Deslizador movido (valor en su rango).
    ValueChanged(f32),
    /// Texto de un campo editado.
    TextChanged(String),
    /// Enter en un campo.
    Submitted(String),
    /// Pestaña, segmento o fila de lista elegida.
    Selected(usize),
    /// Doble clic o Enter sobre una fila de lista.
    Activated(usize),
    /// Un popover o diálogo se cerró por Escape o clic afuera.
    Dismissed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: Id,
    pub kind: ActionKind,
}

/// Estado de interacción de un nodo al pintarse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    /// El foco llegó por teclado: se dibuja el anillo de foco (como `:focus-visible`).
    pub focus_visible: bool,
}

impl State {
    pub fn show_focus_ring(&self) -> bool {
        self.focused && self.focus_visible
    }
}

/// Operaciones de portapapeles pedidas por un widget para que ejecute el backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy { target: ClipboardTarget, text: String },
    RequestPaste { target: ClipboardTarget, widget: Id },
}

/// Pedidos que un widget hace al árbol mientras maneja un evento.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Requests {
    pub repaint: bool,
    pub relayout: bool,
    pub reposition: bool,
    pub capture: bool,
    pub release: bool,
    pub focus: bool,
    pub close_overlay: bool,
}

pub struct EventCx<'a> {
    pub id: Id,
    /// Rectángulo del widget en coordenadas lógicas de ventana.
    pub rect: Rect,
    pub text: &'a mut TextSystem,
    pub theme: &'a Theme,
    pub mods: Modifiers,
    pub(crate) actions: &'a mut Vec<Action>,
    pub(crate) clipboard: &'a mut Vec<ClipboardOp>,
    pub(crate) req: Requests,
}

impl<'a> EventCx<'a> {
    pub(crate) fn new(
        id: Id,
        rect: Rect,
        text: &'a mut TextSystem,
        theme: &'a Theme,
        mods: Modifiers,
        actions: &'a mut Vec<Action>,
        clipboard: &'a mut Vec<ClipboardOp>,
    ) -> Self {
        Self { id, rect, text, theme, mods, actions, clipboard, req: Requests::default() }
    }

    pub fn emit(&mut self, kind: ActionKind) {
        self.actions.push(Action { id: self.id, kind });
    }

    /// Copia `text` a la selección X11 indicada (`CLIPBOARD` o `PRIMARY`).
    pub fn copy_clipboard(&mut self, target: ClipboardTarget, text: impl Into<String>) {
        self.clipboard.push(ClipboardOp::Copy { target, text: text.into() });
    }

    /// Pide pegar desde la selección X11 indicada; el texto llegará en [`Event::Paste`].
    pub fn request_paste(&mut self, target: ClipboardTarget) {
        self.clipboard.push(ClipboardOp::RequestPaste { target, widget: self.id });
    }

    /// Volver a pintar este widget (solo su rectángulo).
    pub fn repaint(&mut self) {
        self.req.repaint = true;
    }

    /// El tamaño del widget pudo cambiar: recalcular layout.
    pub fn relayout(&mut self) {
        self.req.relayout = true;
        self.req.repaint = true;
    }

    /// Cambió el desplazamiento de los hijos (sin cambiar tamaños).
    pub fn scrolled(&mut self) {
        self.req.reposition = true;
        self.req.repaint = true;
    }

    /// Recibir los movimientos del puntero aunque salga del widget (arrastre).
    pub fn capture_pointer(&mut self) {
        self.req.capture = true;
    }

    pub fn release_pointer(&mut self) {
        self.req.release = true;
    }

    pub fn request_focus(&mut self) {
        self.req.focus = true;
    }

    /// Cerrar el popover o diálogo que contiene a este widget.
    pub fn close_overlay(&mut self) {
        self.req.close_overlay = true;
    }
}

/// Un elemento de la interfaz. Los nodos los posiciona `taffy`; el widget pinta y reacciona.
pub trait Widget: Any {
    /// Nombre corto para depuración e informes de desborde.
    fn name(&self) -> &'static str;

    /// Estilo de layout inicial (`taffy`). Se puede cambiar luego con [`crate::Ui::set_style`].
    fn style(&self) -> Style {
        Style::default()
    }

    /// `true` si el widget tiene contenido propio que medir (texto, íconos).
    fn has_measure(&self) -> bool {
        false
    }

    /// Tamaño del contenido para una hoja del árbol.
    fn measure(&mut self, _text: &mut TextSystem, _known: Size<Option<f32>>, _avail: Size<AvailableSpace>) -> Size<f32> {
        Size::ZERO
    }

    /// Ajusta el estilo de un hijo al agregarlo (p. ej. un área desplazable no lo encoge).
    fn adjust_child_style(&self, _style: &mut Style) {}

    fn paint(&mut self, cx: &mut PaintCx<'_>, rect: Rect, state: State);

    /// Se pinta después de los hijos (barras de desplazamiento, bordes encima).
    fn paint_after(&mut self, _cx: &mut PaintCx<'_>, _rect: Rect, _state: State) {}

    /// Devuelve `true` si consumió el evento.
    fn event(&mut self, _ev: &Event, _cx: &mut EventCx<'_>) -> bool {
        false
    }

    /// Recibe hover y clics (los contenedores no).
    fn interactive(&self) -> bool {
        false
    }

    fn focusable(&self) -> bool {
        false
    }

    fn cursor(&self) -> CursorShape {
        CursorShape::Default
    }

    /// Recorta a los hijos a su rectángulo.
    fn clips(&self) -> bool {
        false
    }

    /// Desplazamiento aplicado a los hijos (áreas desplazables).
    fn scroll_offset(&self) -> (f32, f32) {
        (0.0, 0.0)
    }

    /// Avisa el tamaño del contenido de los hijos frente al propio (para desplazamiento).
    fn set_content_size(&mut self, _content: (f32, f32), _viewport: (f32, f32)) {}

    /// Lo que puede manchar al pintarse: el rectángulo más anillos de foco y sombras.
    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect.inflate(6.0)
    }

    /// Texto que el informe de desborde debería mirar (si se elide, no cuenta como desborde).
    fn overflows(&mut self, _text: &mut TextSystem, _rect: Rect) -> bool {
        false
    }
}

/// Acceso tipado a widgets guardados como `Box<dyn Widget>`.
pub(crate) fn downcast_mut<T: Widget>(w: &mut dyn Widget) -> Option<&mut T> {
    (w as &mut dyn Any).downcast_mut::<T>()
}

pub(crate) fn downcast_ref<T: Widget>(w: &dyn Widget) -> Option<&T> {
    (w as &dyn Any).downcast_ref::<T>()
}
