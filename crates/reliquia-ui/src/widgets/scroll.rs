//! Área desplazable vertical con barra de 4 px (6 px con el puntero encima).

use taffy::Style;

use crate::event::{Event, PointerButton};
use crate::geom::Rect;
use crate::layout::{StyleExt, col};
use crate::paint::PaintCx;
use crate::theme::{Tok, metrics};
use crate::widget::{EventCx, State, Widget};

/// Geometría y arrastre de una barra de desplazamiento vertical (la comparten
/// [`ScrollView`] y [`super::VirtualList`]).
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ScrollBar {
    pub offset: f32,
    pub content: f32,
    pub viewport: f32,
    pub hover: bool,
    drag: Option<(f32, f32)>,
}

impl ScrollBar {
    /// Franja sensible al puntero, a la derecha.
    const HIT_W: f32 = 12.0;

    pub fn max_offset(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    pub fn scrollable(&self) -> bool {
        self.content > self.viewport + 0.5
    }

    pub fn clamp(&mut self) {
        self.offset = self.offset.clamp(0.0, self.max_offset()).round();
    }

    /// Devuelve `true` si el desplazamiento cambió.
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        let before = self.offset;
        self.offset += dy;
        self.clamp();
        (self.offset - before).abs() > 0.0
    }

    fn thumb(&self, r: Rect) -> Rect {
        let h = (r.h * r.h / self.content.max(1.0)).max(24.0).min(r.h);
        let t = if self.max_offset() > 0.0 { self.offset / self.max_offset() } else { 0.0 };
        let w = if self.hover || self.drag.is_some() { metrics::SCROLLBAR_HOVER } else { metrics::SCROLLBAR };
        Rect::new(r.right() - 2.0 - w, r.y + (r.h - h) * t, w, h)
    }

    fn in_track(&self, r: Rect, x: f32, y: f32) -> bool {
        self.scrollable() && x >= r.right() - Self::HIT_W && r.contains(x, y)
    }

    pub fn paint(&self, cx: &mut PaintCx<'_>, r: Rect) {
        if !self.scrollable() {
            return;
        }
        let t = self.thumb(r);
        let c = cx.color(if self.drag.is_some() { Tok::TextTertiary } else { Tok::BorderStrong });
        cx.fill_rrect(t, t.w / 2.0, c);
    }

    /// Maneja hover y arrastre de la barra. `Some(true)` si cambió el desplazamiento.
    pub fn event(&mut self, ev: &Event, r: Rect) -> Option<bool> {
        match ev {
            Event::PointerMove { x, y } => {
                if let Some((start_y, start_off)) = self.drag {
                    let thumb = self.thumb(r);
                    let travel = (r.h - thumb.h).max(1.0);
                    let before = self.offset;
                    self.offset = start_off + (y - start_y) * self.max_offset() / travel;
                    self.clamp();
                    return Some(self.offset != before);
                }
                let hover = self.in_track(r, *x, *y);
                if hover != self.hover {
                    self.hover = hover;
                    return Some(false);
                }
                None
            }
            Event::PointerLeave if self.drag.is_none() && self.hover => {
                self.hover = false;
                Some(false)
            }
            Event::PointerDown { x, y, button: PointerButton::Primary } if self.in_track(r, *x, *y) => {
                let thumb = self.thumb(r);
                if !(thumb.y..thumb.bottom()).contains(y) {
                    // Clic en el riel: saltar una página hacia ese lado.
                    let page = if *y < thumb.y { -r.h } else { r.h };
                    self.offset += page * 0.9;
                    self.clamp();
                }
                self.drag = Some((*y, self.offset));
                Some(true)
            }
            Event::PointerUp { .. } if self.drag.is_some() => {
                self.drag = None;
                Some(false)
            }
            _ => None,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// Columna desplazable. Los hijos no se encogen: el excedente se desplaza.
pub struct ScrollView {
    style: Style,
    pub(crate) bar: ScrollBar,
}

impl ScrollView {
    pub fn new() -> Self {
        Self { style: col().scroll_y().grow(1.0), bar: ScrollBar::default() }
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style.scroll_y();
        self
    }

    pub fn offset(&self) -> f32 {
        self.bar.offset
    }

    pub fn set_offset(&mut self, y: f32) {
        self.bar.offset = y;
        self.bar.clamp();
    }
}

impl Default for ScrollView {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for ScrollView {
    fn name(&self) -> &'static str {
        "ScrollView"
    }
    fn style(&self) -> Style {
        self.style.clone()
    }
    fn adjust_child_style(&self, style: &mut Style) {
        style.flex_shrink = 0.0;
    }
    fn clips(&self) -> bool {
        true
    }
    fn interactive(&self) -> bool {
        true
    }
    fn scroll_offset(&self) -> (f32, f32) {
        (0.0, self.bar.offset)
    }
    fn set_content_size(&mut self, content: (f32, f32), viewport: (f32, f32)) {
        self.bar.content = content.1;
        self.bar.viewport = viewport.1;
        self.bar.clamp();
    }
    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect
    }
    fn paint(&mut self, _cx: &mut PaintCx<'_>, _r: Rect, _st: State) {}
    fn paint_after(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        self.bar.paint(cx, r);
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if let Event::Scroll { dy, .. } = ev {
            if self.bar.scroll_by(*dy) {
                cx.scrolled();
                return true;
            }
            return false;
        }
        match self.bar.event(ev, cx.rect) {
            Some(true) => {
                cx.scrolled();
                true
            }
            Some(false) => {
                cx.repaint();
                true
            }
            None => matches!(ev, Event::PointerDown { .. } | Event::PointerUp { .. }),
        }
    }
}
