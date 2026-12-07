//! Pestañas (secciones) y control segmentado (elegir entre 2 y 4 valores).

use taffy::{AvailableSpace, Size, Style};

use crate::event::{Event, Key, PointerButton};
use crate::geom::Rect;
use crate::layout::StyleExt;
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

/// Elementos dispuestos en fila: guarda las cajas de cada uno para el hit-test.
struct Strip {
    items: Vec<TextLayout>,
    boxes: Vec<Rect>,
    selected: usize,
    hovered: Option<usize>,
}

impl Strip {
    fn new(items: &[&str], selected: usize) -> Self {
        Self {
            items: items.iter().map(|s| TextLayout::new(*s, type_scale::LABEL, Overflow::Clip)).collect(),
            boxes: Vec::new(),
            selected: selected.min(items.len().saturating_sub(1)),
            hovered: None,
        }
    }

    fn widths(&mut self, ts: &mut TextSystem) -> Vec<f32> {
        self.items.iter_mut().map(|l| l.layout(ts, None).0.ceil()).collect()
    }

    fn index_at(&self, x: f32, y: f32) -> Option<usize> {
        self.boxes.iter().position(|b| b.contains(x, y))
    }

    /// Manejo común: hover, clic y flechas. Devuelve `Some(i)` si cambió la selección.
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> (bool, Option<usize>) {
        let n = self.items.len();
        match ev {
            Event::PointerMove { x, y } => {
                let h = self.index_at(*x, *y);
                if h != self.hovered {
                    self.hovered = h;
                    cx.repaint();
                }
                (true, None)
            }
            Event::PointerLeave => {
                self.hovered = None;
                cx.repaint();
                (true, None)
            }
            Event::PointerDown { .. } => (true, None),
            Event::PointerUp { x, y, button: PointerButton::Primary } => match self.index_at(*x, *y) {
                Some(i) if i != self.selected => (true, Some(i)),
                _ => (true, None),
            },
            Event::Key(k) if n > 0 => {
                let to = match k.key {
                    Key::Left => (self.selected + n - 1) % n,
                    Key::Right => (self.selected + 1) % n,
                    Key::Home => 0,
                    Key::End => n - 1,
                    _ => return (false, None),
                };
                (true, (to != self.selected).then_some(to))
            }
            Event::FocusIn | Event::FocusOut => {
                cx.repaint();
                (false, None)
            }
            _ => (false, None),
        }
    }
}

/// Pestañas de 36 px: subrayado cobre en la activa, gris en hover, línea de base a todo el ancho.
pub struct Tabs {
    strip: Strip,
}

impl Tabs {
    const GAP: f32 = 24.0;
    const PAD: f32 = 2.0;

    pub fn new(items: &[&str], selected: usize) -> Self {
        Self { strip: Strip::new(items, selected) }
    }

    pub fn selected(&self) -> usize {
        self.strip.selected
    }

    pub fn set_selected(&mut self, i: usize) {
        self.strip.selected = i.min(self.strip.items.len().saturating_sub(1));
    }
}

impl Widget for Tabs {
    fn name(&self) -> &'static str {
        "Tabs"
    }
    fn style(&self) -> Style {
        Style::default().h(metrics::TAB_H).shrink(0.0).min_w(0.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        let ws = self.strip.widths(ts);
        let total: f32 = ws.iter().map(|w| w + 2.0 * Self::PAD).sum::<f32>() + Self::GAP * (ws.len().saturating_sub(1)) as f32;
        Size { width: total, height: metrics::TAB_H }
    }
    fn interactive(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        let base = cx.color(Tok::Border);
        cx.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), base);
        let ws = self.strip.widths(&mut cx.res.text);
        self.strip.boxes.clear();
        let mut x = r.x;
        for (i, w) in ws.iter().enumerate() {
            let b = Rect::new(x, r.y, w + 2.0 * Self::PAD, r.h);
            self.strip.boxes.push(b);
            let active = i == self.strip.selected;
            let hot = self.strip.hovered == Some(i);
            if active && st.show_focus_ring() {
                let ring = cx.color(Tok::Copper);
                cx.stroke_rrect(Rect::new(b.x - 4.0, b.y + 4.0, b.w + 8.0, b.h - 8.0), metrics::RADIUS_SM, 2.0, ring);
            }
            let fg = cx.color(if active || hot { Tok::Text } else { Tok::TextSecondary });
            let th = self.strip.items[i].style().line_height;
            cx.text(&mut self.strip.items[i], b.x + Self::PAD, (r.y + (r.h - th) / 2.0).round(), fg);
            if active || hot {
                let line = cx.color(if active { Tok::Copper } else { Tok::BorderStrong });
                cx.fill_rect(Rect::new(b.x, r.bottom() - 2.0, b.w, 2.0), line);
            }
            x += b.w + Self::GAP;
        }
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        let (handled, changed) = self.strip.event(ev, cx);
        if let Some(i) = changed {
            self.strip.selected = i;
            cx.emit(ActionKind::Selected(i));
            cx.repaint();
        }
        handled
    }
}

/// Control segmentado: fondo sutil, segmento activo como superficie elevada.
pub struct Segmented {
    strip: Strip,
}

impl Segmented {
    const PAD_X: f32 = 12.0;
    const INSET: f32 = 2.0;

    pub fn new(items: &[&str], selected: usize) -> Self {
        Self { strip: Strip::new(items, selected) }
    }

    pub fn selected(&self) -> usize {
        self.strip.selected
    }

    pub fn set_selected(&mut self, i: usize) {
        self.strip.selected = i.min(self.strip.items.len().saturating_sub(1));
    }
}

impl Widget for Segmented {
    fn name(&self) -> &'static str {
        "Segmented"
    }
    fn style(&self) -> Style {
        Style::default().h(metrics::SEGMENT_H + 2.0 * Self::INSET).shrink(0.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        let ws = self.strip.widths(ts);
        let total: f32 = ws.iter().map(|w| w + 2.0 * Self::PAD_X).sum::<f32>() + 2.0 * Self::INSET;
        Size { width: total, height: metrics::SEGMENT_H + 2.0 * Self::INSET }
    }
    fn interactive(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        true
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        if st.show_focus_ring() {
            super::button::focus_ring(cx, r, metrics::RADIUS_MD);
        }
        let bg = cx.color(Tok::Subtle);
        cx.fill_rrect(r, metrics::RADIUS_MD, bg);
        let ws = self.strip.widths(&mut cx.res.text);
        self.strip.boxes.clear();
        let mut x = r.x + Self::INSET;
        for (i, w) in ws.iter().enumerate() {
            let b = Rect::new(x, r.y + Self::INSET, w + 2.0 * Self::PAD_X, metrics::SEGMENT_H);
            self.strip.boxes.push(b);
            let active = i == self.strip.selected;
            if active {
                let sh = cx.color(Tok::Shadow);
                cx.shadow_ex(b, metrics::RADIUS_SM, 1.0, 1.0, sh);
                let (f, br) = (cx.color(Tok::Surface), cx.color(Tok::Border));
                cx.frame(b, metrics::RADIUS_SM, Some(f), Some(br));
            }
            let hot = self.strip.hovered == Some(i);
            let fg = cx.color(if active || hot { Tok::Text } else { Tok::TextSecondary });
            let th = self.strip.items[i].style().line_height;
            cx.text(&mut self.strip.items[i], b.x + Self::PAD_X, (b.y + (b.h - th) / 2.0).round(), fg);
            x += b.w;
        }
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        let (handled, changed) = self.strip.event(ev, cx);
        if let Some(i) = changed {
            self.strip.selected = i;
            cx.emit(ActionKind::Selected(i));
            cx.repaint();
        }
        handled
    }
}
