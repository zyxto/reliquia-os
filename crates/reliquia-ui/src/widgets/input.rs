//! Campo de texto: normal, contraseña (con ojo para mostrar) y búsqueda (con atajo).

use taffy::{AvailableSpace, Size, Style};

use crate::event::{CursorShape, Event, Key, PointerButton};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::StyleExt;
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

const BULLET: char = '•';
const ICON_GAP: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Text,
    Password,
    Search,
}

pub struct TextInput {
    kind: InputKind,
    text: String,
    shown: TextLayout,
    placeholder: TextLayout,
    hint: Option<TextLayout>,
    /// Byte del cursor y del ancla de la selección en `text`.
    cursor: usize,
    anchor: usize,
    scroll_x: f32,
    pub error: bool,
    pub disabled: bool,
    revealed: bool,
    focused: bool,
    dragging: bool,
    max_chars: usize,
}

impl TextInput {
    pub fn new(kind: InputKind) -> Self {
        Self {
            kind,
            text: String::new(),
            shown: TextLayout::new("", type_scale::BODY, Overflow::Clip),
            placeholder: TextLayout::new("", type_scale::BODY, Overflow::Ellipsis),
            hint: None,
            cursor: 0,
            anchor: 0,
            scroll_x: 0.0,
            error: false,
            disabled: false,
            revealed: false,
            focused: false,
            dragging: false,
            max_chars: 1024,
        }
    }

    pub fn text_field() -> Self {
        Self::new(InputKind::Text)
    }

    pub fn password() -> Self {
        Self::new(InputKind::Password)
    }

    /// Búsqueda con una pista de atajo a la derecha (p. ej. «Esc»).
    pub fn search(hint: impl Into<String>) -> Self {
        let mut s = Self::new(InputKind::Search);
        s.hint = Some(TextLayout::new(hint, type_scale::SMALL_STRONG, Overflow::Clip));
        s
    }

    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder.set_text(&text.into());
        self
    }

    pub fn value(mut self, text: impl Into<String>) -> Self {
        self.set_text(&text.into());
        self
    }

    pub fn max_chars(mut self, n: usize) -> Self {
        self.max_chars = n;
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str) {
        self.text = text.chars().take(self.max_chars).collect();
        self.cursor = self.text.len();
        self.anchor = self.cursor;
        self.sync_shown();
    }

    pub fn set_error(&mut self, e: bool) {
        self.error = e;
    }

    fn sync_shown(&mut self) {
        let shown = match (self.kind, self.revealed) {
            (InputKind::Password, false) => BULLET.to_string().repeat(self.text.chars().count()),
            _ => self.text.clone(),
        };
        self.shown.set_text(&shown);
    }

    /// Byte en `text` → byte en lo que se muestra (las viñetas ocupan 3 bytes).
    fn to_shown(&self, idx: usize) -> usize {
        if self.kind == InputKind::Password && !self.revealed {
            self.text[..idx].chars().count() * BULLET.len_utf8()
        } else {
            idx
        }
    }

    fn from_shown(&self, idx: usize) -> usize {
        if self.kind == InputKind::Password && !self.revealed {
            let n = idx / BULLET.len_utf8();
            self.text.char_indices().nth(n).map_or(self.text.len(), |(i, _)| i)
        } else {
            idx.min(self.text.len())
        }
    }

    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    fn prev_boundary(&self, i: usize) -> usize {
        self.text[..i].char_indices().next_back().map_or(0, |(p, _)| p)
    }

    fn next_boundary(&self, i: usize) -> usize {
        self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    fn prev_word(&self, i: usize) -> usize {
        let s = &self.text[..i];
        let trimmed = s.trim_end_matches(|c: char| !c.is_alphanumeric());
        trimmed.rfind(|c: char| !c.is_alphanumeric()).map_or(0, |p| p + trimmed[p..].chars().next().map_or(1, char::len_utf8))
    }

    fn next_word(&self, i: usize) -> usize {
        let s = &self.text[i..];
        let skip = s.find(|c: char| c.is_alphanumeric()).unwrap_or(s.len());
        let rest = &s[skip..];
        i + skip + rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len())
    }

    fn delete_selection(&mut self) -> bool {
        if !self.has_selection() {
            return false;
        }
        let (a, b) = self.selection();
        self.text.replace_range(a..b, "");
        self.cursor = a;
        self.anchor = a;
        true
    }

    fn insert(&mut self, s: &str) {
        self.delete_selection();
        let room = self.max_chars.saturating_sub(self.text.chars().count());
        let s: String = s.chars().filter(|c| !c.is_control()).take(room).collect();
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
        self.anchor = self.cursor;
    }

    /// Rectángulo interior donde va el texto, y los de los adornos.
    fn parts(&self, r: Rect, ts: &mut TextSystem) -> (Rect, Option<Rect>, Option<Rect>) {
        let pad = metrics::FIELD_PAD_X;
        let mut inner = Rect::new(r.x + pad, r.y, r.w - 2.0 * pad, r.h);
        let mut lead = None;
        let mut trail = None;
        if self.kind == InputKind::Search {
            lead = Some(Rect::new(inner.x, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0));
            inner.x += 16.0 + ICON_GAP;
            inner.w -= 16.0 + ICON_GAP;
        }
        if self.kind == InputKind::Password {
            trail = Some(Rect::new(r.right() - pad - 16.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0));
            inner.w -= 16.0 + ICON_GAP;
        }
        if let Some(h) = &self.hint {
            let _ = ts;
            let w = 28.0f32.max(h.text().chars().count() as f32 * 7.0 + 12.0);
            trail = Some(Rect::new(r.right() - pad + 4.0 - w, r.y + (r.h - 20.0) / 2.0, w, 20.0));
            inner.w -= w + ICON_GAP - 4.0;
        }
        (inner, lead, trail)
    }

    fn hit_cursor(&mut self, ts: &mut TextSystem, inner: Rect, x: f32) -> usize {
        self.shown.layout(ts, None);
        let shown_idx = self.shown.hit_index(ts, x - inner.x + self.scroll_x);
        self.from_shown(shown_idx)
    }

    fn changed(&mut self, cx: &mut EventCx<'_>) {
        self.sync_shown();
        cx.emit(ActionKind::TextChanged(self.text.clone()));
        cx.repaint();
    }
}

impl Widget for TextInput {
    fn name(&self) -> &'static str {
        "TextInput"
    }

    fn style(&self) -> Style {
        Style::default().h(metrics::CONTROL_H).min_w(96.0).shrink(1.0)
    }

    fn has_measure(&self) -> bool {
        true
    }

    fn measure(&mut self, _ts: &mut TextSystem, known: Size<Option<f32>>, avail: Size<AvailableSpace>) -> Size<f32> {
        let w = known.width.unwrap_or(match avail.width {
            AvailableSpace::Definite(w) => w.min(240.0),
            AvailableSpace::MinContent => 96.0,
            AvailableSpace::MaxContent => 240.0,
        });
        Size { width: w, height: metrics::CONTROL_H }
    }

    fn interactive(&self) -> bool {
        !self.disabled
    }

    fn focusable(&self) -> bool {
        !self.disabled
    }

    fn cursor(&self) -> CursorShape {
        CursorShape::Text
    }

    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect.inflate(metrics::FIELD_RING + 1.0)
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let radius = metrics::RADIUS_MD;
        if self.focused && !self.disabled {
            let ring = cx.color(if self.error { Tok::DangerSubtle } else { Tok::CopperSubtle });
            cx.fill_rrect(r.inflate(metrics::FIELD_RING), radius + metrics::FIELD_RING, ring);
        }
        let fill = cx.color(if self.disabled { Tok::Subtle } else { Tok::Surface });
        let border = cx.color(if self.disabled {
            Tok::Border
        } else if self.error {
            Tok::Danger
        } else if self.focused {
            Tok::Copper
        } else {
            Tok::BorderStrong
        });
        cx.frame(r, radius, Some(fill), Some(border));

        let (inner, lead, trail) = self.parts(r, &mut cx.res.text);
        let muted = cx.color(Tok::TextTertiary);
        if let Some(l) = lead {
            cx.icon(Icon::Search, l.x, l.y.round(), 16.0, muted, None);
        }
        if let Some(t) = trail {
            match (&mut self.hint, self.kind) {
                (Some(h), _) => {
                    let (bg, br) = (cx.color(Tok::Subtle), cx.color(Tok::Border));
                    let t = Rect::new(t.x.round(), t.y.round(), t.w.round(), t.h);
                    cx.frame(t, metrics::RADIUS_SM, Some(bg), Some(br));
                    let (hw, hh) = h.layout(&mut cx.res.text, None);
                    let fg = cx.color(Tok::TextSecondary);
                    cx.text(h, (t.x + (t.w - hw) / 2.0).round(), (t.y + (t.h - hh) / 2.0).round(), fg);
                }
                (None, InputKind::Password) => {
                    let c = cx.color(if self.revealed { Tok::Copper } else { Tok::TextTertiary });
                    cx.icon(Icon::Eye, t.x, t.y.round(), 16.0, c, None);
                }
                _ => {}
            }
        }

        let (tw, th) = self.shown.layout(&mut cx.res.text, None);
        let caret_x = self.shown.cursor_x(&cx.res.text, self.to_shown(self.cursor));
        // Mantener el cursor visible desplazando el texto.
        if caret_x - self.scroll_x > inner.w - 1.0 {
            self.scroll_x = caret_x - inner.w + 1.0;
        } else if caret_x < self.scroll_x {
            self.scroll_x = caret_x;
        }
        self.scroll_x = self.scroll_x.min((tw - inner.w + 1.0).max(0.0)).max(0.0);
        let ty = (r.y + (r.h - th) / 2.0).round();
        let text_x = (inner.x - self.scroll_x).round();
        let disabled = self.disabled;
        let focused = self.focused;
        let has_sel = self.has_selection();
        let (sa, sb) = self.selection();
        let (sa, sb) = (self.to_shown(sa), self.to_shown(sb));
        let empty = self.text.is_empty();
        let shown = &mut self.shown;
        let placeholder = &mut self.placeholder;
        cx.with_clip(Rect::new(inner.x - 1.0, r.y, inner.w + 2.0, r.h), |cx| {
            if empty {
                let c = cx.color(Tok::TextTertiary);
                placeholder.layout(&mut cx.res.text, Some(inner.w.max(1.0)));
                cx.text(placeholder, inner.x, ty, c);
            } else {
                if has_sel && focused {
                    let x0 = shown.cursor_x(&cx.res.text, sa);
                    let x1 = shown.cursor_x(&cx.res.text, sb);
                    let c = cx.color(Tok::CopperSubtle);
                    cx.fill_rect(Rect::new(text_x + x0, ty, x1 - x0, th), c);
                }
                let c = cx.color(if disabled { Tok::TextTertiary } else { Tok::Text });
                cx.text(shown, text_x, ty, c);
            }
            if focused && !disabled {
                let c = cx.color(Tok::Copper);
                cx.fill_rect(Rect::new((text_x + caret_x).round(), ty, 1.0, th), c);
            }
        });
    }

    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        if self.disabled {
            return false;
        }
        match ev {
            Event::FocusIn => {
                self.focused = true;
                cx.repaint();
                false
            }
            Event::FocusOut => {
                self.focused = false;
                self.dragging = false;
                self.anchor = self.cursor;
                cx.repaint();
                false
            }
            Event::PointerDown { x, button: PointerButton::Primary, .. } => {
                let (inner, _, trail) = self.parts(cx.rect, cx.text);
                if self.kind == InputKind::Password && trail.is_some_and(|t| t.inflate(6.0).contains(*x, cx.rect.center().1)) {
                    self.revealed = !self.revealed;
                    self.sync_shown();
                    cx.repaint();
                    return true;
                }
                let idx = self.hit_cursor(cx.text, inner, *x);
                self.cursor = idx;
                if !cx.mods.shift {
                    self.anchor = idx;
                }
                self.dragging = true;
                cx.request_focus();
                cx.repaint();
                true
            }
            Event::PointerMove { x, .. } if self.dragging => {
                let (inner, _, _) = self.parts(cx.rect, cx.text);
                let idx = self.hit_cursor(cx.text, inner, *x);
                if idx != self.cursor {
                    self.cursor = idx;
                    cx.repaint();
                }
                true
            }
            Event::PointerUp { .. } => {
                self.dragging = false;
                true
            }
            Event::Key(k) => {
                let shift = k.mods.shift;
                let ctrl = k.mods.ctrl;
                let moved = |s: &mut Self, to: usize| {
                    s.cursor = to;
                    if !shift {
                        s.anchor = to;
                    }
                };
                match &k.key {
                    Key::Enter => {
                        cx.emit(ActionKind::Submitted(self.text.clone()));
                        true
                    }
                    Key::Escape if self.kind == InputKind::Search && !self.text.is_empty() => {
                        self.text.clear();
                        self.cursor = 0;
                        self.anchor = 0;
                        self.changed(cx);
                        true
                    }
                    Key::Backspace => {
                        if !self.delete_selection() && self.cursor > 0 {
                            let from = if ctrl { self.prev_word(self.cursor) } else { self.prev_boundary(self.cursor) };
                            self.text.replace_range(from..self.cursor, "");
                            self.cursor = from;
                            self.anchor = from;
                        }
                        self.changed(cx);
                        true
                    }
                    Key::Delete => {
                        if !self.delete_selection() && self.cursor < self.text.len() {
                            let to = if ctrl { self.next_word(self.cursor) } else { self.next_boundary(self.cursor) };
                            self.text.replace_range(self.cursor..to, "");
                        }
                        self.changed(cx);
                        true
                    }
                    Key::Left => {
                        let to = if self.has_selection() && !shift {
                            self.selection().0
                        } else if ctrl {
                            self.prev_word(self.cursor)
                        } else {
                            self.prev_boundary(self.cursor)
                        };
                        moved(self, to);
                        cx.repaint();
                        true
                    }
                    Key::Right => {
                        let to = if self.has_selection() && !shift {
                            self.selection().1
                        } else if ctrl {
                            self.next_word(self.cursor)
                        } else {
                            self.next_boundary(self.cursor)
                        };
                        moved(self, to);
                        cx.repaint();
                        true
                    }
                    Key::Home => {
                        moved(self, 0);
                        cx.repaint();
                        true
                    }
                    Key::End => {
                        let end = self.text.len();
                        moved(self, end);
                        cx.repaint();
                        true
                    }
                    Key::Char('a') | Key::Char('A') if ctrl => {
                        self.anchor = 0;
                        self.cursor = self.text.len();
                        cx.repaint();
                        true
                    }
                    _ => match &k.text {
                        Some(t) if !ctrl && !k.mods.alt && !t.is_empty() => {
                            self.insert(t);
                            self.changed(cx);
                            true
                        }
                        _ => false,
                    },
                }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_jumps() {
        let t = TextInput::text_field().value("netbook taller-2");
        assert_eq!(t.prev_word(t.text.len()), "netbook taller-".len());
        assert_eq!(t.prev_word("netbook ".len()), 0);
        assert_eq!(t.next_word(0), "netbook".len());
    }

    #[test]
    fn password_maps_bullets_to_bytes() {
        let mut t = TextInput::password().value("añb");
        t.sync_shown();
        assert_eq!(t.shown.text(), "•••");
        assert_eq!(t.to_shown("añ".len()), 6);
        assert_eq!(t.from_shown(6), "añ".len());
    }

    #[test]
    fn insert_respects_max_chars() {
        let mut t = TextInput::text_field().max_chars(4);
        t.insert("ñandú");
        assert_eq!(t.text(), "ñand");
    }
}
