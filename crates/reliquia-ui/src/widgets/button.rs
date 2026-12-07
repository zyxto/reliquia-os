//! Botón: primario, secundario, fantasma y peligro. 32 px de alto, radio 6.

use taffy::{AvailableSpace, Size, Style};

use crate::event::{CursorShape, Event, Key, PointerButton};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::StyleExt;
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// Una sola acción principal por vista (tinta).
    Primary,
    Secondary,
    /// Sin borde ni relleno hasta el hover.
    Ghost,
    /// Acción destructiva (borde y texto de peligro).
    Danger,
}

/// Dibuja el anillo de foco de los controles: cobre a 4 px y superficie a 2 px.
pub(crate) fn focus_ring(cx: &mut PaintCx<'_>, r: Rect, radius: f32) {
    let copper = cx.color(Tok::Copper);
    let surface = cx.color(Tok::Surface);
    cx.fill_rrect(r.inflate(metrics::FOCUS_OUTER), radius + metrics::FOCUS_OUTER, copper);
    cx.fill_rrect(r.inflate(metrics::FOCUS_INNER), radius + metrics::FOCUS_INNER, surface);
}

pub struct Button {
    label: Option<TextLayout>,
    icon: Option<Icon>,
    kind: ButtonKind,
    disabled: bool,
    small: bool,
}

impl Button {
    pub fn new(label: impl Into<String>, kind: ButtonKind) -> Self {
        Self {
            label: Some(TextLayout::new(label, type_scale::LABEL, Overflow::Ellipsis)),
            icon: None,
            kind,
            disabled: false,
            small: false,
        }
    }

    pub fn primary(label: impl Into<String>) -> Self {
        Self::new(label, ButtonKind::Primary)
    }

    pub fn secondary(label: impl Into<String>) -> Self {
        Self::new(label, ButtonKind::Secondary)
    }

    pub fn ghost(label: impl Into<String>) -> Self {
        Self::new(label, ButtonKind::Ghost)
    }

    pub fn danger(label: impl Into<String>) -> Self {
        Self::new(label, ButtonKind::Danger)
    }

    /// Botón cuadrado de solo ícono (fantasma). Poné una ayuda con `Ui::set_tooltip`.
    pub fn icon_only(icon: Icon) -> Self {
        Self { label: None, icon: Some(icon), kind: ButtonKind::Ghost, disabled: false, small: false }
    }

    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// 28 px de alto (acciones dentro de notificaciones o filas).
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }

    pub fn set_disabled(&mut self, d: bool) {
        self.disabled = d;
    }

    pub fn set_label(&mut self, text: &str) {
        if let Some(l) = &mut self.label {
            l.set_text(text);
        }
    }

    pub fn set_kind(&mut self, kind: ButtonKind) {
        self.kind = kind;
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    fn height(&self) -> f32 {
        if self.small { metrics::CONTROL_H_SMALL } else { metrics::CONTROL_H }
    }

    /// (relleno, borde, texto) según tipo y estado.
    fn colors(&self, st: State) -> (Option<Tok>, Option<Tok>, Tok) {
        if self.disabled {
            let border = if self.kind == ButtonKind::Ghost { None } else { Some(Tok::Border) };
            let fill = if self.kind == ButtonKind::Ghost { None } else { Some(Tok::Subtle) };
            return (fill, border, Tok::TextTertiary);
        }
        let hot = st.hovered || st.pressed;
        match self.kind {
            ButtonKind::Primary => (Some(if hot { Tok::InkHover } else { Tok::Ink }), None, Tok::InkText),
            ButtonKind::Secondary => {
                (Some(if hot { Tok::Hover } else { Tok::Surface }), Some(Tok::BorderStrong), Tok::Text)
            }
            ButtonKind::Ghost => {
                let fill = if hot {
                    Some(Tok::Hover)
                } else if st.show_focus_ring() {
                    Some(Tok::Surface)
                } else {
                    None
                };
                (fill, None, Tok::Text)
            }
            ButtonKind::Danger => {
                (Some(if hot { Tok::DangerSubtle } else { Tok::Surface }), Some(Tok::Danger), Tok::Danger)
            }
        }
    }
}

impl Widget for Button {
    fn name(&self) -> &'static str {
        "Button"
    }

    fn style(&self) -> Style {
        let h = self.height();
        if self.label.is_none() {
            return Style::default().w(h).h(h).shrink(0.0);
        }
        let pad = if self.small { 10.0 } else { metrics::BUTTON_PAD_X };
        Style::default().h(h).pad_xy(pad, 0.0).shrink(0.0).min_w(0.0)
    }

    fn has_measure(&self) -> bool {
        self.label.is_some()
    }

    fn measure(&mut self, ts: &mut TextSystem, _known: Size<Option<f32>>, _avail: Size<AvailableSpace>) -> Size<f32> {
        let icon_w = if self.icon.is_some() { metrics::ICON + 6.0 } else { 0.0 };
        let (w, _) = self.label.as_mut().map_or((0.0, 0.0), |l| l.layout(ts, None));
        Size { width: (w + icon_w).ceil(), height: 16.0 }
    }

    fn interactive(&self) -> bool {
        !self.disabled
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn cursor(&self) -> CursorShape {
        CursorShape::Default
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        let radius = metrics::RADIUS_MD;
        if st.show_focus_ring() && !self.disabled {
            focus_ring(cx, r, radius);
        }
        let (fill, border, text) = self.colors(st);
        let fill = fill.map(|t| cx.color(t));
        let border = border.map(|t| cx.color(t));
        cx.frame(r, radius, fill, border);
        let fg = cx.color(text);

        let icon_w = if self.icon.is_some() { metrics::ICON } else { 0.0 };
        match &mut self.label {
            None => {
                if let Some(icon) = self.icon {
                    cx.icon_centered(icon, r, metrics::ICON, fg);
                }
            }
            Some(label) => {
                let pad = if self.small { 10.0 } else { metrics::BUTTON_PAD_X };
                let gap = if self.icon.is_some() { 6.0 } else { 0.0 };
                let avail = (r.w - 2.0 * pad - icon_w - gap).max(1.0);
                let (tw, th) = label.layout(&mut cx.res.text, Some(avail));
                let total = icon_w + gap + tw;
                let mut x = (r.x + (r.w - total) / 2.0).round();
                if let Some(icon) = self.icon {
                    cx.icon(icon, x, (r.y + (r.h - icon_w) / 2.0).round(), icon_w, fg, None);
                    x += icon_w + gap;
                }
                cx.text(label, x, (r.y + (r.h - th) / 2.0).round(), fg);
            }
        }
    }

    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match ev {
            Event::PointerUp { x, y, button: PointerButton::Primary } => {
                if cx.rect.contains(*x, *y) {
                    cx.emit(ActionKind::Clicked);
                }
                cx.repaint();
                true
            }
            Event::PointerDown { .. } => {
                cx.repaint();
                true
            }
            Event::Key(k) if matches!(k.key, Key::Enter | Key::Space) => {
                cx.emit(ActionKind::Clicked);
                true
            }
            _ => false,
        }
    }
}
