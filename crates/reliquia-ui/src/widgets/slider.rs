//! Deslizador (riel de 4 px, manija de 14) y barra de progreso.

use taffy::Style;

use crate::event::{Event, Key};
use crate::geom::Rect;
use crate::layout::StyleExt;
use crate::paint::{PaintCx, Radii};
use crate::theme::{Tok, metrics};
use crate::widget::{ActionKind, EventCx, State, Widget};

const HANDLE: f32 = 14.0;
const TRACK: f32 = 4.0;

pub struct Slider {
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    pub disabled: bool,
    dragging: bool,
}

impl Slider {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        let mut s = Self { value: min, min, max, step: (max - min) / 100.0, disabled: false, dragging: false };
        s.value = s.clamp(value);
        s
    }

    /// Paso del teclado (flechas). Re-Pág/Av-Pág mueven diez pasos.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step.max(f32::EPSILON);
        self
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn set_value(&mut self, v: f32) {
        self.value = self.clamp(v);
    }

    fn clamp(&self, v: f32) -> f32 {
        v.clamp(self.min.min(self.max), self.max.max(self.min))
    }

    fn fraction(&self) -> f32 {
        if (self.max - self.min).abs() < f32::EPSILON { 0.0 } else { (self.value - self.min) / (self.max - self.min) }
    }

    fn value_at(&self, r: Rect, x: f32) -> f32 {
        let usable = (r.w - HANDLE).max(1.0);
        let f = ((x - r.x - HANDLE / 2.0) / usable).clamp(0.0, 1.0);
        let raw = self.min + f * (self.max - self.min);
        let snapped = (raw / self.step).round() * self.step;
        self.clamp(snapped)
    }

    fn set_and_emit(&mut self, v: f32, cx: &mut EventCx<'_>) {
        let v = self.clamp(v);
        if (v - self.value).abs() > f32::EPSILON {
            self.value = v;
            cx.emit(ActionKind::ValueChanged(v));
            cx.repaint();
        }
    }
}

impl Widget for Slider {
    fn name(&self) -> &'static str {
        "Slider"
    }
    fn style(&self) -> Style {
        Style::default().h(20.0).min_w(80.0)
    }
    fn interactive(&self) -> bool {
        !self.disabled
    }
    fn focusable(&self) -> bool {
        !self.disabled
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        let usable = (r.w - HANDLE).max(0.0);
        let hx = (r.x + usable * self.fraction()).round();
        let ty = (r.y + (r.h - TRACK) / 2.0).round();
        let split = hx + HANDLE / 2.0;
        let (fill, rail) = if self.disabled {
            (cx.color(Tok::BorderStrong), cx.color(Tok::Border))
        } else {
            (cx.color(Tok::Copper), cx.color(Tok::Border))
        };
        cx.fill_rrect_radii(Rect::new(r.x, ty, split - r.x, TRACK), Radii(2.0, 0.0, 0.0, 2.0), fill);
        cx.fill_rrect_radii(Rect::new(split, ty, r.right() - split, TRACK), Radii(0.0, 2.0, 2.0, 0.0), rail);

        let h = Rect::new(hx, (r.y + (r.h - HANDLE) / 2.0).round(), HANDLE, HANDLE);
        let focused = st.focused && !self.disabled;
        if focused {
            let ring = cx.color(Tok::CopperSubtle);
            cx.fill_rrect(h.inflate(metrics::FIELD_RING), metrics::RADIUS_SM + metrics::FIELD_RING, ring);
        } else if !self.disabled {
            // Sombra mínima del diseño (y 1, desenfoque 2) para separar la manija del riel.
            let sh = cx.color(Tok::Shadow);
            cx.shadow_ex(h, metrics::RADIUS_SM, 1.0, 2.0, sh);
        }
        let knob = cx.color(Tok::Knob);
        let border = cx.color(if focused || self.dragging { Tok::Copper } else { Tok::BorderStrong });
        cx.frame(h, metrics::RADIUS_SM, Some(knob), Some(border));
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match ev {
            Event::PointerDown { x, .. } => {
                self.dragging = true;
                cx.capture_pointer();
                let v = self.value_at(cx.rect, *x);
                self.set_and_emit(v, cx);
                cx.repaint();
                true
            }
            Event::PointerMove { x, .. } if self.dragging => {
                let v = self.value_at(cx.rect, *x);
                self.set_and_emit(v, cx);
                true
            }
            Event::PointerUp { .. } => {
                self.dragging = false;
                cx.release_pointer();
                cx.repaint();
                true
            }
            Event::FocusIn | Event::FocusOut => {
                cx.repaint();
                false
            }
            Event::Key(k) => {
                let big = self.step * 10.0;
                let v = match k.key {
                    Key::Left | Key::Down => self.value - self.step,
                    Key::Right | Key::Up => self.value + self.step,
                    Key::PageDown => self.value - big,
                    Key::PageUp => self.value + big,
                    Key::Home => self.min,
                    Key::End => self.max,
                    _ => return false,
                };
                self.set_and_emit(v, cx);
                true
            }
            // Con Mayús: la rueda sobre un deslizador no debe robarle el desplazamiento a la página.
            Event::Scroll { dy, .. } if cx.mods.shift => {
                let v = self.value - dy.signum() * self.step;
                self.set_and_emit(v, cx);
                true
            }
            _ => false,
        }
    }
}

/// Barra de progreso determinada. No anima si no avanza (cero CPU en reposo).
pub struct Progress {
    value: f32,
}

impl Progress {
    /// `value` entre 0 y 1.
    pub fn new(value: f32) -> Self {
        Self { value: value.clamp(0.0, 1.0) }
    }
    pub fn set_value(&mut self, v: f32) {
        self.value = v.clamp(0.0, 1.0);
    }
    pub fn value(&self) -> f32 {
        self.value
    }
}

impl Widget for Progress {
    fn name(&self) -> &'static str {
        "Progress"
    }
    fn style(&self) -> Style {
        Style::default().h(TRACK).min_w(40.0)
    }
    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let (rail, fill) = (cx.color(Tok::Border), cx.color(Tok::Copper));
        cx.fill_rrect(r, 2.0, rail);
        let w = (r.w * self.value).round();
        if w > 0.0 {
            cx.fill_rrect(Rect::new(r.x, r.y, w, r.h), 2.0, fill);
        }
    }
}
