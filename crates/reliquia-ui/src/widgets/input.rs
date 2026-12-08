//! Campo de texto: normal, contraseña (con ojo para mostrar) y búsqueda (con atajo).

use std::time::{Duration, Instant};

use taffy::{AvailableSpace, Size, Style};

use crate::event::{ClipboardTarget, CursorShape, Event, Key, PointerButton};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::StyleExt;
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

const BULLET: char = '•';
const ICON_GAP: f32 = 8.0;
const MULTI_CLICK: Duration = Duration::from_millis(400);
const CLICK_SLOP: f32 = 6.0;
const MAX_UNDO: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
struct UndoEntry {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    None,
    InsertWord,
    Delete,
}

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
    last_click: Option<(Instant, f32, u8)>,
    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    last_edit: EditKind,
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
            last_click: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit: EditKind::None,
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
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit = EditKind::None;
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

    fn selected_text(&self) -> &str {
        let (a, b) = self.selection();
        &self.text[a..b]
    }

    fn can_copy(&self) -> bool {
        self.kind != InputKind::Password || self.revealed
    }

    fn publish_primary(&self, cx: &mut EventCx<'_>) {
        if self.has_selection() && self.can_copy() {
            cx.copy_clipboard(ClipboardTarget::Primary, self.selected_text());
        }
    }

    fn snapshot(&self) -> UndoEntry {
        UndoEntry { text: self.text.clone(), cursor: self.cursor, anchor: self.anchor }
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.last() != Some(&snap) {
            if self.undo_stack.len() >= MAX_UNDO {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(snap);
        }
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else { return false };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.text = prev.text;
        self.cursor = prev.cursor.min(self.text.len());
        self.anchor = prev.anchor.min(self.text.len());
        self.last_edit = EditKind::None;
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else { return false };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.text = next.text;
        self.cursor = next.cursor.min(self.text.len());
        self.anchor = next.anchor.min(self.text.len());
        self.last_edit = EditKind::None;
        true
    }

    /// Rango (inicio, fin) en bytes de la palabra bajo `idx` (para doble clic).
    fn word_bounds(&self, idx: usize) -> (usize, usize) {
        if self.text.is_empty() {
            return (0, 0);
        }
        let classify = |c: char| -> u8 {
            if c.is_alphanumeric() || c == '_' {
                1
            } else if c.is_whitespace() {
                2
            } else {
                3
            }
        };
        let probe = if idx < self.text.len() { idx } else { self.prev_boundary(self.text.len()) };
        let Some(ch) = self.text[probe..].chars().next() else {
            return (0, self.text.len());
        };
        let cls = classify(ch);
        let mut start = probe;
        while start > 0 {
            let p = self.prev_boundary(start);
            if self.text[p..start].chars().next().is_some_and(|c| classify(c) == cls) {
                start = p;
            } else {
                break;
            }
        }
        let mut end = self.next_boundary(probe);
        while end < self.text.len() {
            let n = self.next_boundary(end);
            if self.text[end..n].chars().next().is_some_and(|c| classify(c) == cls) {
                end = n;
            } else {
                break;
            }
        }
        (start, end)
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
                let now = Instant::now();
                let clicks = match self.last_click {
                    Some((at, lx, count)) if !cx.mods.shift && now.duration_since(at) <= MULTI_CLICK && (*x - lx).abs() <= CLICK_SLOP => {
                        (count % 3) + 1
                    }
                    _ => 1,
                };
                self.last_click = Some((now, *x, clicks));
                self.last_edit = EditKind::None;
                match clicks {
                    2 => {
                        let (a, b) = self.word_bounds(idx);
                        self.anchor = a;
                        self.cursor = b;
                        self.dragging = false;
                        self.publish_primary(cx);
                    }
                    3 => {
                        self.anchor = 0;
                        self.cursor = self.text.len();
                        self.dragging = false;
                        self.publish_primary(cx);
                    }
                    _ => {
                        self.cursor = idx;
                        if !cx.mods.shift {
                            self.anchor = idx;
                        } else {
                            self.publish_primary(cx);
                        }
                        self.dragging = true;
                    }
                }
                cx.request_focus();
                cx.repaint();
                true
            }
            Event::PointerDown { x, button: PointerButton::Middle, .. } => {
                let (inner, _, _) = self.parts(cx.rect, cx.text);
                let idx = self.hit_cursor(cx.text, inner, *x);
                self.cursor = idx;
                self.anchor = idx;
                self.dragging = false;
                self.last_edit = EditKind::None;
                cx.request_focus();
                cx.request_paste(ClipboardTarget::Primary);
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
                let was_dragging = self.dragging;
                self.dragging = false;
                if was_dragging {
                    self.publish_primary(cx);
                }
                true
            }
            Event::Paste(text) => {
                if !text.is_empty() {
                    self.push_undo();
                    self.last_edit = EditKind::None;
                    self.insert(text);
                    self.changed(cx);
                }
                true
            }
            Event::Key(k) => {
                let shift = k.mods.shift;
                let ctrl = k.mods.ctrl;
                let moved = |s: &mut Self, to: usize, cx: &mut EventCx<'_>| {
                    s.cursor = to;
                    s.last_edit = EditKind::None;
                    if !shift {
                        s.anchor = to;
                    } else {
                        s.publish_primary(cx);
                    }
                };
                match &k.key {
                    Key::Enter => {
                        cx.emit(ActionKind::Submitted(self.text.clone()));
                        true
                    }
                    Key::Escape if self.kind == InputKind::Search && !self.text.is_empty() => {
                        self.push_undo();
                        self.last_edit = EditKind::None;
                        self.text.clear();
                        self.cursor = 0;
                        self.anchor = 0;
                        self.changed(cx);
                        true
                    }
                    Key::Backspace => {
                        if self.has_selection() || self.cursor > 0 {
                            if self.last_edit != EditKind::Delete || ctrl || self.has_selection() {
                                self.push_undo();
                            }
                            self.last_edit = if ctrl || self.has_selection() { EditKind::None } else { EditKind::Delete };
                            if !self.delete_selection() && self.cursor > 0 {
                                let from = if ctrl { self.prev_word(self.cursor) } else { self.prev_boundary(self.cursor) };
                                self.text.replace_range(from..self.cursor, "");
                                self.cursor = from;
                                self.anchor = from;
                            }
                            self.changed(cx);
                        }
                        true
                    }
                    Key::Delete => {
                        if self.has_selection() || self.cursor < self.text.len() {
                            if self.last_edit != EditKind::Delete || ctrl || self.has_selection() {
                                self.push_undo();
                            }
                            self.last_edit = if ctrl || self.has_selection() { EditKind::None } else { EditKind::Delete };
                            if !self.delete_selection() && self.cursor < self.text.len() {
                                let to = if ctrl { self.next_word(self.cursor) } else { self.next_boundary(self.cursor) };
                                self.text.replace_range(self.cursor..to, "");
                            }
                            self.changed(cx);
                        }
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
                        moved(self, to, cx);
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
                        moved(self, to, cx);
                        cx.repaint();
                        true
                    }
                    Key::Home => {
                        moved(self, 0, cx);
                        cx.repaint();
                        true
                    }
                    Key::End => {
                        let end = self.text.len();
                        moved(self, end, cx);
                        cx.repaint();
                        true
                    }
                    Key::Char('a') | Key::Char('A') if ctrl => {
                        self.anchor = 0;
                        self.cursor = self.text.len();
                        self.last_edit = EditKind::None;
                        self.publish_primary(cx);
                        cx.repaint();
                        true
                    }
                    Key::Char('c') | Key::Char('C') if ctrl => {
                        if self.has_selection() && self.can_copy() {
                            cx.copy_clipboard(ClipboardTarget::Clipboard, self.selected_text());
                        }
                        true
                    }
                    Key::Char('x') | Key::Char('X') if ctrl => {
                        if self.has_selection() {
                            if self.can_copy() {
                                cx.copy_clipboard(ClipboardTarget::Clipboard, self.selected_text());
                            }
                            self.push_undo();
                            self.last_edit = EditKind::None;
                            self.delete_selection();
                            self.changed(cx);
                        }
                        true
                    }
                    Key::Char('v') | Key::Char('V') if ctrl => {
                        cx.request_paste(ClipboardTarget::Clipboard);
                        true
                    }
                    Key::Char('z') | Key::Char('Z') if ctrl => {
                        let changed = if shift { self.redo() } else { self.undo() };
                        if changed {
                            self.changed(cx);
                        }
                        true
                    }
                    Key::Char('y') | Key::Char('Y') if ctrl => {
                        if self.redo() {
                            self.changed(cx);
                        }
                        true
                    }
                    _ => match &k.text {
                        Some(t) if !ctrl && !k.mods.alt && !t.is_empty() => {
                            let is_ws = t.chars().all(char::is_whitespace);
                            if self.has_selection() || self.last_edit != EditKind::InsertWord || is_ws {
                                self.push_undo();
                            }
                            self.last_edit = if is_ws { EditKind::None } else { EditKind::InsertWord };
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
    use crate::event::{KeyEvent, Modifiers};
    use crate::widget::ClipboardOp;
    use crate::{ThemeMode, Ui};

    #[test]
    fn word_jumps() {
        let t = TextInput::text_field().value("netbook taller-2");
        assert_eq!(t.prev_word(t.text.len()), "netbook taller-".len());
        assert_eq!(t.prev_word("netbook ".len()), 0);
        assert_eq!(t.next_word(0), "netbook".len());
    }

    #[test]
    fn word_bounds_selects_word_and_punctuation() {
        let t = TextInput::text_field().value("hola mundo-2");
        assert_eq!(t.word_bounds(2), (0, 4));
        assert_eq!(t.word_bounds(7), (5, 10));
        assert_eq!(t.word_bounds(10), (10, 11));
        assert_eq!(t.word_bounds(12), (11, 12));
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

    #[test]
    fn double_click_copy_paste_and_undo_redo() {
        let mut ui = Ui::new(ThemeMode::Light, 1.0, 400, 120);
        let root = ui.root();
        let id = ui.add(root, TextInput::text_field().value("hola mundo"));
        ui.update();
        let rect = ui.rect(id);

        // Doble clic sobre «hola» selecciona la palabra y publica PRIMARY.
        let click_x = rect.x + 18.0;
        let click_y = rect.center().1;
        ui.pointer_down(click_x, click_y, PointerButton::Primary);
        ui.pointer_up(click_x, click_y, PointerButton::Primary);
        ui.pointer_down(click_x, click_y, PointerButton::Primary);
        ui.pointer_up(click_x, click_y, PointerButton::Primary);
        assert_eq!(ui.get::<TextInput>(id).unwrap().selected_text(), "hola");
        assert!(ui.take_clipboard_ops().contains(&ClipboardOp::Copy {
            target: ClipboardTarget::Primary,
            text: "hola".into(),
        }));

        // Ctrl+C copia a CLIPBOARD.
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        ui.key(KeyEvent { key: Key::Char('c'), text: None, mods: ctrl });
        assert_eq!(
            ui.take_clipboard_ops(),
            vec![ClipboardOp::Copy { target: ClipboardTarget::Clipboard, text: "hola".into() }]
        );

        // Ctrl+V pide pegar y al entregar el texto reemplaza la selección.
        ui.key(KeyEvent { key: Key::Char('v'), text: None, mods: ctrl });
        assert_eq!(
            ui.take_clipboard_ops(),
            vec![ClipboardOp::RequestPaste { target: ClipboardTarget::Clipboard, widget: id }]
        );
        ui.deliver_paste(id, "chau".into());
        assert_eq!(ui.get::<TextInput>(id).unwrap().text(), "chau mundo");

        // Ctrl+Z deshace y Ctrl+Shift+Z rehace.
        ui.key(KeyEvent { key: Key::Char('z'), text: None, mods: ctrl });
        assert_eq!(ui.get::<TextInput>(id).unwrap().text(), "hola mundo");
        let ctrl_shift = Modifiers { ctrl: true, shift: true, ..Default::default() };
        ui.key(KeyEvent { key: Key::Char('z'), text: None, mods: ctrl_shift });
        assert_eq!(ui.get::<TextInput>(id).unwrap().text(), "chau mundo");

        // Clic central pide PRIMARY.
        ui.pointer_down(click_x, click_y, PointerButton::Middle);
        assert!(ui.take_clipboard_ops().contains(&ClipboardOp::RequestPaste {
            target: ClipboardTarget::Primary,
            widget: id,
        }));
    }

    #[test]
    fn hidden_password_does_not_leak_to_clipboard() {
        let mut ui = Ui::new(ThemeMode::Light, 1.0, 400, 120);
        let root = ui.root();
        let id = ui.add(root, TextInput::password().value("secreto"));
        ui.update();
        ui.set_focus(Some(id), true);
        let ctrl = Modifiers { ctrl: true, ..Default::default() };
        ui.key(KeyEvent { key: Key::Char('a'), text: None, mods: ctrl });
        ui.key(KeyEvent { key: Key::Char('c'), text: None, mods: ctrl });
        assert!(ui.take_clipboard_ops().is_empty());
    }
}
