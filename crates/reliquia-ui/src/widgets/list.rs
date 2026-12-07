//! Lista virtual: filas de alto fijo (36 px), solo se moldean y pintan las visibles.
//!
//! La lista no crea un nodo por fila: le pide los datos a un [`ListModel`] y guarda
//! el texto moldeado de las filas visibles. Una lista de 50 000 paquetes cuesta lo
//! mismo que una de 20 en memoria de interfaz.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use taffy::Style;

use crate::event::{Event, Key, PointerButton};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::StyleExt;
use crate::paint::PaintCx;
use crate::text::{Overflow, TextLayout};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{ActionKind, EventCx, State, Widget};

use super::scroll::ScrollBar;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// Datos de una fila.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListRow {
    pub label: String,
    /// Texto secundario a la derecha (tamaño, versión, estado).
    pub detail: Option<String>,
    pub leading: Option<Icon>,
    pub trailing: Option<Icon>,
}

impl ListRow {
    pub fn new(label: impl Into<String>) -> Self {
        Self { label: label.into(), ..Default::default() }
    }
    pub fn detail(mut self, d: impl Into<String>) -> Self {
        self.detail = Some(d.into());
        self
    }
    pub fn leading(mut self, i: Icon) -> Self {
        self.leading = Some(i);
        self
    }
    pub fn trailing(mut self, i: Icon) -> Self {
        self.trailing = Some(i);
        self
    }
}

/// Fuente de filas. Se implementa para `Vec<ListRow>` y para cualquier closure.
pub trait ListModel {
    fn len(&self) -> usize;
    fn row(&self, index: usize) -> ListRow;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl ListModel for Vec<ListRow> {
    fn len(&self) -> usize {
        Vec::len(self)
    }
    fn row(&self, index: usize) -> ListRow {
        self[index].clone()
    }
}

/// Modelo calculado: `FnModel(n, |i| ListRow::new(...))`.
pub struct FnModel<F: Fn(usize) -> ListRow>(pub usize, pub F);

impl<F: Fn(usize) -> ListRow> ListModel for FnModel<F> {
    fn len(&self) -> usize {
        self.0
    }
    fn row(&self, index: usize) -> ListRow {
        (self.1)(index)
    }
}

struct RowCache {
    row: ListRow,
    label: TextLayout,
    detail: Option<TextLayout>,
}

pub struct VirtualList {
    model: Box<dyn ListModel>,
    selected: Option<usize>,
    hovered: Option<usize>,
    bar: ScrollBar,
    cache: HashMap<usize, RowCache>,
    last_click: Option<(usize, Instant)>,
    rect: Rect,
    style: Style,
}

impl VirtualList {
    pub const ROW_H: f32 = metrics::ROW_H;

    pub fn new(model: impl ListModel + 'static) -> Self {
        Self {
            model: Box::new(model),
            selected: None,
            hovered: None,
            bar: ScrollBar::default(),
            cache: HashMap::new(),
            last_click: None,
            rect: Rect::ZERO,
            style: Style::default().grow(1.0).min_h(Self::ROW_H * 2.0),
        }
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn set_model(&mut self, model: impl ListModel + 'static) {
        self.model = Box::new(model);
        self.cache.clear();
        self.selected = self.selected.filter(|s| *s < self.model.len());
        self.hovered = None;
        self.bar.content = self.content_h();
        self.bar.clamp();
    }

    pub fn len(&self) -> usize {
        self.model.len()
    }

    pub fn is_empty(&self) -> bool {
        self.model.is_empty()
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn set_selected(&mut self, i: Option<usize>) {
        self.selected = i.filter(|i| *i < self.model.len());
        if let Some(i) = self.selected {
            self.ensure_visible(i);
        }
    }

    /// Filas con texto moldeado en memoria (para pruebas y diagnóstico).
    pub fn cached_rows(&self) -> usize {
        self.cache.len()
    }

    fn content_h(&self) -> f32 {
        self.model.len() as f32 * Self::ROW_H
    }

    fn index_at(&self, y: f32) -> Option<usize> {
        let i = ((y - self.rect.y + self.bar.offset) / Self::ROW_H).floor();
        (i >= 0.0 && (i as usize) < self.model.len()).then_some(i as usize)
    }

    fn ensure_visible(&mut self, i: usize) {
        let top = i as f32 * Self::ROW_H;
        if top < self.bar.offset {
            self.bar.offset = top;
        } else if top + Self::ROW_H > self.bar.offset + self.bar.viewport {
            self.bar.offset = top + Self::ROW_H - self.bar.viewport;
        }
        self.bar.clamp();
    }

    fn select(&mut self, i: usize, cx: &mut EventCx<'_>) {
        if self.selected != Some(i) {
            self.selected = Some(i);
            cx.emit(ActionKind::Selected(i));
        }
        self.ensure_visible(i);
        cx.repaint();
    }
}

impl Widget for VirtualList {
    fn name(&self) -> &'static str {
        "VirtualList"
    }
    fn style(&self) -> Style {
        self.style.clone()
    }
    fn interactive(&self) -> bool {
        true
    }
    fn focusable(&self) -> bool {
        !self.model.is_empty()
    }
    fn clips(&self) -> bool {
        true
    }
    fn set_content_size(&mut self, _content: (f32, f32), viewport: (f32, f32)) {
        self.bar.viewport = viewport.1;
        self.bar.content = self.content_h();
        self.bar.clamp();
    }
    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect.inflate(4.0)
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, st: State) {
        self.rect = r;
        self.bar.viewport = r.h;
        self.bar.content = self.content_h();
        self.bar.clamp();
        let n = self.model.len();
        let first = (self.bar.offset / Self::ROW_H).floor() as usize;
        let last = (((self.bar.offset + r.h) / Self::ROW_H).ceil() as usize).min(n);
        // Fuera de la ventana visible (con un margen), el texto moldeado se suelta.
        let keep = first.saturating_sub(4)..(last + 4);
        self.cache.retain(|i, _| keep.contains(i));

        let visible = cx.visible();
        let has_bar = self.bar.scrollable();
        let model = &self.model;
        let cache = &mut self.cache;
        let (selected, hovered, offset) = (self.selected, self.hovered, self.bar.offset);
        let focus_visible = st.show_focus_ring();
        cx.with_clip(r, |cx| {
            for i in first..last {
                let y = r.y + i as f32 * Self::ROW_H - offset;
                let row_r = Rect::new(r.x, y, r.w - if has_bar { 12.0 } else { 0.0 }, Self::ROW_H);
                if !row_r.intersects(&visible) {
                    continue;
                }
                let entry = cache.entry(i).or_insert_with(|| {
                    let row = model.row(i);
                    RowCache {
                        label: TextLayout::new(row.label.clone(), type_scale::BODY, Overflow::Ellipsis),
                        detail: row.detail.as_ref().map(|d| TextLayout::new(d.clone(), type_scale::SMALL, Overflow::Clip)),
                        row,
                    }
                });
                let is_sel = selected == Some(i);
                let bg = if is_sel {
                    Some(Tok::CopperSubtle)
                } else if hovered == Some(i) {
                    Some(Tok::Hover)
                } else {
                    None
                };
                if let Some(bg) = bg {
                    let c = cx.color(bg);
                    cx.fill_rrect(row_r, metrics::RADIUS_SM, c);
                }
                if is_sel && focus_visible {
                    let c = cx.color(Tok::Copper);
                    cx.stroke_rrect(row_r, metrics::RADIUS_SM, 1.0, c);
                }
                let fg = cx.color(Tok::Text);
                let muted = cx.color(Tok::TextTertiary);
                let mut x = row_r.x + 10.0;
                let mut right = row_r.right() - 10.0;
                let iy = (y + (Self::ROW_H - 16.0) / 2.0).round();
                if let Some(icon) = entry.row.leading {
                    cx.icon(icon, x, iy, 16.0, fg, None);
                    x += 16.0 + 10.0;
                }
                if let Some(icon) = entry.row.trailing {
                    right -= 16.0;
                    let c = if is_sel { cx.color(Tok::Copper) } else { muted };
                    cx.icon(icon, right, iy, 16.0, c, None);
                    right -= 10.0;
                }
                if let Some(d) = &mut entry.detail {
                    let (dw, dh) = d.layout(&mut cx.res.text, None);
                    right -= dw;
                    cx.text(d, right.round(), (y + (Self::ROW_H - dh) / 2.0).round(), muted);
                    right -= 10.0;
                }
                let (_, lh) = entry.label.layout(&mut cx.res.text, Some((right - x).max(1.0)));
                cx.text(&mut entry.label, x, (y + (Self::ROW_H - lh) / 2.0).round(), fg);
            }
        });
        if n == 0 {
            // Nada que mostrar: el contenedor decide el mensaje de lista vacía.
        }
    }
    fn paint_after(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        self.bar.paint(cx, r);
    }
    fn event(&mut self, ev: &Event, cx: &mut EventCx<'_>) -> bool {
        self.rect = cx.rect;
        if let Event::Scroll { dy, .. } = ev {
            if self.bar.scroll_by(*dy) {
                if let Some(h) = self.hovered {
                    let _ = h;
                    self.hovered = None;
                }
                cx.repaint();
                return true;
            }
            return false;
        }
        match self.bar.event(ev, cx.rect) {
            Some(changed) => {
                if changed {
                    self.hovered = None;
                }
                cx.repaint();
                return true;
            }
            None if self.bar.dragging() => return true,
            None => {}
        }
        let n = self.model.len();
        match ev {
            Event::PointerMove { y, .. } => {
                let h = if self.bar.hover { None } else { self.index_at(*y) };
                if h != self.hovered {
                    self.hovered = h;
                    cx.repaint();
                }
                true
            }
            Event::PointerLeave => {
                if self.hovered.take().is_some() {
                    cx.repaint();
                }
                true
            }
            Event::PointerDown { y, button: PointerButton::Primary, .. } => {
                if let Some(i) = self.index_at(*y) {
                    let now = Instant::now();
                    let double = self.last_click.is_some_and(|(j, t)| j == i && now - t < DOUBLE_CLICK);
                    self.select(i, cx);
                    if double {
                        cx.emit(ActionKind::Activated(i));
                        self.last_click = None;
                    } else {
                        self.last_click = Some((i, now));
                    }
                }
                true
            }
            Event::FocusIn | Event::FocusOut => {
                cx.repaint();
                false
            }
            Event::Key(k) if n > 0 => {
                let page = (self.bar.viewport / Self::ROW_H).floor().max(1.0) as usize;
                let cur = self.selected;
                let to = match k.key {
                    Key::Down => cur.map_or(0, |c| (c + 1).min(n - 1)),
                    Key::Up => cur.map_or(0, |c| c.saturating_sub(1)),
                    Key::PageDown => cur.map_or(0, |c| (c + page).min(n - 1)),
                    Key::PageUp => cur.map_or(0, |c| c.saturating_sub(page)),
                    Key::Home => 0,
                    Key::End => n - 1,
                    Key::Enter | Key::Space => {
                        if let Some(c) = cur {
                            cx.emit(ActionKind::Activated(c));
                        }
                        return true;
                    }
                    _ => return false,
                };
                self.select(to, cx);
                true
            }
            _ => false,
        }
    }
}
