//! Casilla, opción e interruptor. Cobre = encendido o elegido.

use taffy::{AvailableSpace, Size, Style};

use crate::event::{Event, Key, PointerButton};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::{StyleExt, row};
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

const BOX: f32 = 16.0;
const LABEL_GAP: f32 = 8.0;

fn small_ring(cx: &mut PaintCx<'_>, r: Rect, radius: f32) {
    super::button::focus_ring(cx, r, radius);
}

fn measure_with_label(label: &mut Option<TextLayout>, ts: &mut TextSystem, control_w: f32, control_h: f32) -> Size<f32> {
    match label {
        Some(l) => {
            let (w, h) = l.layout(ts, None);
            Size { width: control_w + LABEL_GAP + w.ceil(), height: h.max(control_h) }
        }
        None => Size { width: control_w, height: control_h },
    }
}

fn paint_label(cx: &mut PaintCx<'_>, label: &mut Option<TextLayout>, r: Rect, x: f32, disabled: bool) {
    if let Some(l) = label {
        let (_, h) = l.layout(&mut cx.res.text, Some((r.right() - x).max(1.0)));
        let c = cx.color(if disabled { Tok::TextTertiary } else { Tok::Text });
        cx.text(l, x, (r.y + (r.h - h) / 2.0).round(), c);
    }
}

/// Clic o Espacio/Enter: el manejo común de los tres controles.
fn activation(ev: &Event, cx: &mut EventCx<'_>) -> Option<bool> {
    match ev {
        Event::PointerUp { x, y, button: PointerButton::Primary } => {
            cx.repaint();
            Some(cx.rect.contains(*x, *y))
        }
        Event::PointerDown { .. } => {
            cx.repaint();
            Some(false)
        }
        Event::Key(k) if matches!(k.key, Key::Space | Key::Enter) => Some(true),
        _ => None,
    }
}

/// Casilla de verificación de 16 px con etiqueta opcional (la etiqueta también es clicable).
pub struct Checkbox {
    pub checked: bool,
    /// Estado intermedio («algunos sí, otros no»).
    pub mixed: bool,
    pub disabled: bool,
    label: Option<TextLayout>,
}

impl Checkbox {
    pub fn new(checked: bool) -> Self {
        Self { checked, mixed: false, disabled: false, label: None }
    }
    pub fn labeled(text: impl Into<String>, checked: bool) -> Self {
        Self { label: Some(TextLayout::new(text, type_scale::BODY, Overflow::Ellipsis)), ..Self::new(checked) }
    }
    pub fn mixed(mut self) -> Self {
        self.mixed = true;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
}

impl Widget for Checkbox {
    fn name(&self) -> &'static str {
        "Checkbox"
    }
    fn style(&self) -> Style {
        row().min_h(BOX).shrink(0.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        measure_with_label(&mut self.label, ts, BOX, BOX)
    }
    fn interactive(&self) -> bool {
        !self.disabled
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        let b = Rect::new(r.x, (r.y + (r.h - BOX) / 2.0).round(), BOX, BOX);
        if st.show_focus_ring() {
            small_ring(cx, b, metrics::RADIUS_SM);
        }
        if self.disabled {
            let (f, br) = (cx.color(Tok::Subtle), cx.color(Tok::Border));
            cx.frame(b, metrics::RADIUS_SM, Some(f), Some(br));
        } else if self.checked || self.mixed {
            let c = cx.color(Tok::Copper);
            cx.fill_rrect(b, metrics::RADIUS_SM, c);
            let fg = cx.color(Tok::CopperText);
            cx.icon(if self.mixed { Icon::Minus } else { Icon::Check }, b.x, b.y, BOX, fg, None);
        } else {
            let f = cx.color(Tok::Surface);
            let br = cx.color(if st.hovered { Tok::TextTertiary } else { Tok::BorderStrong });
            cx.frame(b, metrics::RADIUS_SM, Some(f), Some(br));
        }
        paint_label(cx, &mut self.label, r, r.x + BOX + LABEL_GAP, self.disabled);
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match activation(ev, cx) {
            Some(true) => {
                self.checked = if self.mixed { true } else { !self.checked };
                self.mixed = false;
                cx.emit(ActionKind::Toggled(self.checked));
                cx.repaint();
                true
            }
            Some(false) => true,
            None => false,
        }
    }
}

/// Opción (botón de radio). Las del mismo `group` se excluyen entre sí automáticamente.
pub struct Radio {
    pub checked: bool,
    pub group: u32,
    pub disabled: bool,
    label: Option<TextLayout>,
}

impl Radio {
    pub fn new(group: u32, checked: bool) -> Self {
        Self { checked, group, disabled: false, label: None }
    }
    pub fn labeled(text: impl Into<String>, group: u32, checked: bool) -> Self {
        Self { label: Some(TextLayout::new(text, type_scale::BODY, Overflow::Ellipsis)), ..Self::new(group, checked) }
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
}

impl Widget for Radio {
    fn name(&self) -> &'static str {
        "Radio"
    }
    fn style(&self) -> Style {
        row().min_h(BOX).shrink(0.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        measure_with_label(&mut self.label, ts, BOX, BOX)
    }
    fn interactive(&self) -> bool {
        !self.disabled
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        let b = Rect::new(r.x, (r.y + (r.h - BOX) / 2.0).round(), BOX, BOX);
        let (cxp, cyp) = b.center();
        if st.show_focus_ring() {
            small_ring(cx, b, BOX / 2.0);
        }
        if self.disabled {
            let (f, br) = (cx.color(Tok::Subtle), cx.color(Tok::Border));
            cx.fill_circle(cxp, cyp, BOX / 2.0, f);
            cx.stroke_circle(cxp, cyp, BOX / 2.0, 1.0, br);
        } else if self.checked {
            let (c, dot) = (cx.color(Tok::Copper), cx.color(Tok::CopperText));
            cx.fill_circle(cxp, cyp, BOX / 2.0, c);
            cx.fill_circle(cxp, cyp, 3.0, dot);
        } else {
            let f = cx.color(Tok::Surface);
            let br = cx.color(if st.hovered { Tok::TextTertiary } else { Tok::BorderStrong });
            cx.fill_circle(cxp, cyp, BOX / 2.0, f);
            cx.stroke_circle(cxp, cyp, BOX / 2.0, 1.0, br);
        }
        paint_label(cx, &mut self.label, r, r.x + BOX + LABEL_GAP, self.disabled);
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match activation(ev, cx) {
            Some(true) => {
                if !self.checked {
                    self.checked = true;
                    cx.emit(ActionKind::Toggled(true));
                    cx.repaint();
                }
                true
            }
            Some(false) => true,
            None => false,
        }
    }
}

/// Interruptor de 32×20, rectangular a propósito (radio 6, perilla de 12 con radio 4).
pub struct Switch {
    pub on: bool,
    pub disabled: bool,
}

impl Switch {
    pub const W: f32 = 32.0;
    pub const H: f32 = 20.0;

    pub fn new(on: bool) -> Self {
        Self { on, disabled: false }
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
}

impl Widget for Switch {
    fn name(&self) -> &'static str {
        "Switch"
    }
    fn style(&self) -> Style {
        Style::default().w(Self::W).h(Self::H).shrink(0.0)
    }
    fn interactive(&self) -> bool {
        !self.disabled
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        if st.show_focus_ring() {
            small_ring(cx, r, metrics::RADIUS_MD);
        }
        let track = if self.disabled {
            Tok::Hover
        } else if self.on {
            Tok::Copper
        } else if st.hovered {
            Tok::TextTertiary
        } else {
            Tok::BorderStrong
        };
        let c = cx.color(track);
        cx.fill_rrect(r, metrics::RADIUS_MD, c);
        let kx = if self.on { r.right() - 4.0 - 12.0 } else { r.x + 4.0 };
        let k = cx.color(Tok::Knob);
        cx.fill_rrect(Rect::new(kx, r.y + 4.0, 12.0, 12.0), metrics::RADIUS_SM, k);
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match activation(ev, cx) {
            Some(true) => {
                self.on = !self.on;
                cx.emit(ActionKind::Toggled(self.on));
                cx.repaint();
                true
            }
            Some(false) => true,
            None => false,
        }
    }
}
