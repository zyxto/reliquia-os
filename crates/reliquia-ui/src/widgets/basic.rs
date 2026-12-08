//! Contenedores y piezas que no reaccionan: marco, texto, ícono, separador, etiqueta, ayuda.

use taffy::{AvailableSpace, Size, Style};

use crate::geom::Rect;
use crate::icons::Icon;
use crate::layout::{StyleExt, col, row};
use crate::paint::{PaintCx, Radii};
use crate::text::{Overflow, TextLayout, TextStyle, TextSystem};
use crate::theme::{Tok, metrics, type_scale};
use crate::widget::{State, Widget};

/// Qué lados lleva borde un [`Frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sides {
    All,
    Top,
    Bottom,
    Left,
    Right,
}

/// Contenedor con relleno, borde, radio y (solo si flota) la sombra del sistema.
pub struct Frame {
    style: Style,
    fill: Option<Tok>,
    border: Option<Tok>,
    sides: Sides,
    radii: Radii,
    shadow: bool,
    clip: bool,
}

impl Frame {
    /// Columna sin decoración.
    pub fn new() -> Self {
        Self { style: col(), fill: None, border: None, sides: Sides::All, radii: Radii::all(0.0), shadow: false, clip: false }
    }

    /// Fila sin decoración (hijos centrados verticalmente).
    pub fn row() -> Self {
        Self { style: row(), ..Self::new() }
    }

    pub fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    pub fn fill(mut self, tok: Tok) -> Self {
        self.fill = Some(tok);
        self
    }

    pub fn border(mut self, tok: Tok) -> Self {
        self.border = Some(tok);
        self.sides = Sides::All;
        self
    }

    pub fn border_side(mut self, tok: Tok, side: Sides) -> Self {
        self.border = Some(tok);
        self.sides = side;
        self
    }

    pub fn radius(mut self, r: f32) -> Self {
        self.radii = Radii::all(r);
        self
    }

    pub fn radii(mut self, r: Radii) -> Self {
        self.radii = r;
        self
    }

    /// La única sombra del sistema. Usarla solo en superficies que flotan.
    pub fn shadow(mut self) -> Self {
        self.shadow = true;
        self
    }

    /// Recorta a los hijos (p. ej. esquinas de un panel con contenido que desborda).
    pub fn clip(mut self) -> Self {
        self.clip = true;
        self
    }

    pub fn set_fill(&mut self, tok: Option<Tok>) {
        self.fill = tok;
    }
}

impl Default for Frame {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for Frame {
    fn name(&self) -> &'static str {
        "Frame"
    }

    fn style(&self) -> Style {
        self.style.clone()
    }

    fn clips(&self) -> bool {
        self.clip
    }

    fn paint_bounds(&self, rect: Rect) -> Rect {
        if self.shadow {
            let mut b = rect.inflate(metrics::SHADOW_BLUR * 1.6);
            b.h += metrics::SHADOW_Y;
            b
        } else {
            rect.inflate(1.0)
        }
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let Radii(tl, ..) = self.radii;
        if self.shadow {
            cx.shadow(r, tl);
        }
        if let Some(f) = self.fill {
            let c = cx.color(f);
            if self.radii == Radii::all(0.0) {
                cx.fill_rect(r, c);
            } else {
                cx.fill_rrect_radii(r, self.radii, c);
            }
        }
    }

    /// El borde va encima de los hijos: un pie con fondo propio no lo tapa.
    fn paint_after(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let Radii(tl, ..) = self.radii;
        if let Some(b) = self.border {
            let c = cx.color(b);
            match self.sides {
                Sides::All => cx.stroke_rrect(r, tl, 1.0, c),
                Sides::Top => cx.fill_rect(Rect::new(r.x, r.y, r.w, 1.0), c),
                Sides::Bottom => cx.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), c),
                Sides::Left => cx.fill_rect(Rect::new(r.x, r.y, 1.0, r.h), c),
                Sides::Right => cx.fill_rect(Rect::new(r.right() - 1.0, r.y, 1.0, r.h), c),
            }
        }
    }
}

/// Línea divisoria de 1 px (`borde/normal`).
pub struct Divider {
    vertical: bool,
}

impl Divider {
    pub fn horizontal() -> Self {
        Self { vertical: false }
    }
    pub fn vertical() -> Self {
        Self { vertical: true }
    }
}

impl Widget for Divider {
    fn name(&self) -> &'static str {
        "Divider"
    }
    fn style(&self) -> Style {
        if self.vertical { Style::default().w(1.0).shrink(0.0) } else { Style::default().h(1.0).shrink(0.0) }
    }
    fn paint_bounds(&self, rect: Rect) -> Rect {
        rect
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let c = cx.color(Tok::Border);
        cx.fill_rect(r, c);
    }
}

/// Mide un texto para `taffy` según el espacio disponible.
pub(crate) fn measure_text(
    layout: &mut TextLayout,
    ts: &mut TextSystem,
    known: Size<Option<f32>>,
    avail: Size<AvailableSpace>,
) -> Size<f32> {
    let (w, h) = match (known.width, avail.width) {
        (Some(w), _) => {
            let (_, h) = layout.layout(ts, Some(w));
            (w, h)
        }
        (None, AvailableSpace::MinContent) => match layout.overflow() {
            Overflow::Wrap => {
                // Evita moldear con ancho 1 px (que partiría cada letra en una línea en cosmic-text).
                // El ancho mínimo útil es una estimación conservadora de la palabra más larga.
                let max_word_chars = layout.text().split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0);
                let est_w = (max_word_chars as f32 * layout.style().size * 0.55).min(120.0);
                (est_w, layout.style().line_height)
            }
            Overflow::Ellipsis => {
                let (nat, h) = layout.layout(ts, None);
                (nat.min(layout.style().size * 3.0), h)
            }
            Overflow::Clip => layout.layout(ts, None),
        },
        (None, AvailableSpace::Definite(max)) => match layout.overflow() {
            Overflow::Wrap => {
                let (mw, h) = layout.layout(ts, Some(max.max(1.0)));
                (mw.min(max.max(0.0)), h)
            }
            Overflow::Ellipsis | Overflow::Clip => {
                let (nat, nat_h) = layout.layout(ts, None);
                if nat <= max {
                    (nat, nat_h)
                } else {
                    let w = max.max(0.0);
                    let (_, h) = layout.layout(ts, Some(w.max(1.0)));
                    (w, h)
                }
            }
        },
        (None, AvailableSpace::MaxContent) => layout.layout(ts, None),
    };
    Size { width: w.ceil(), height: known.height.unwrap_or(h) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Start,
    Center,
    End,
}

/// Texto. Por defecto: 13/16, `texto/principal`, una línea con «…» si no entra.
pub struct Label {
    layout: TextLayout,
    color: Tok,
    align: TextAlign,
    overflow: Overflow,
}

impl Label {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            layout: TextLayout::new(text, type_scale::BODY, Overflow::Ellipsis),
            color: Tok::Text,
            align: TextAlign::Start,
            overflow: Overflow::Ellipsis,
        }
    }

    /// Párrafo que corta líneas.
    pub fn paragraph(text: impl Into<String>) -> Self {
        Self::new(text).text_style(type_scale::PARAGRAPH).wrap().color(Tok::TextSecondary)
    }

    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.layout.set_style(style);
        self
    }

    pub fn color(mut self, tok: Tok) -> Self {
        self.color = tok;
        self
    }

    pub fn wrap(mut self) -> Self {
        self.overflow = Overflow::Wrap;
        self.layout = TextLayout::new(self.layout.text().to_string(), self.layout.style(), Overflow::Wrap);
        self
    }

    pub fn align(mut self, a: TextAlign) -> Self {
        self.align = a;
        self
    }

    pub fn text(&self) -> &str {
        self.layout.text()
    }

    pub fn set_text(&mut self, text: &str) {
        self.layout.set_text(text);
    }

    pub fn set_color(&mut self, tok: Tok) {
        self.color = tok;
    }
}

impl Widget for Label {
    fn name(&self) -> &'static str {
        "Label"
    }

    fn style(&self) -> Style {
        let s = Style::default();
        if self.overflow == Overflow::Ellipsis { s.min_w(0.0) } else { s }
    }

    fn has_measure(&self) -> bool {
        true
    }

    fn measure(&mut self, ts: &mut TextSystem, known: Size<Option<f32>>, avail: Size<AvailableSpace>) -> Size<f32> {
        measure_text(&mut self.layout, ts, known, avail)
    }

    fn paint_bounds(&self, rect: Rect) -> Rect {
        // Descendentes y acentos pueden asomar apenas fuera de la caja de línea.
        rect.inflate(3.0)
    }

    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let (w, h) = self.layout.layout(&mut cx.res.text, Some(r.w.max(1.0)));
        let x = match self.align {
            TextAlign::Start => r.x,
            TextAlign::Center => r.x + ((r.w - w) / 2.0).max(0.0),
            TextAlign::End => r.x + (r.w - w).max(0.0),
        };
        let y = r.y + ((r.h - h) / 2.0).max(0.0);
        let c = cx.color(self.color);
        cx.text(&mut self.layout, x.round(), y.round(), c);
    }

    fn overflows(&mut self, ts: &mut TextSystem, r: Rect) -> bool {
        match self.overflow {
            Overflow::Wrap => self.layout.layout(ts, Some(r.w)).1 > r.h + 0.5,
            Overflow::Clip => self.layout.layout(ts, None).0 > r.w + 0.5,
            Overflow::Ellipsis => false,
        }
    }
}

/// Ícono suelto de 16 px (o el tamaño que se pida).
pub struct IconView {
    icon: Icon,
    size: f32,
    color: Tok,
}

impl IconView {
    pub fn new(icon: Icon) -> Self {
        Self { icon, size: metrics::ICON, color: Tok::Text }
    }
    pub fn color(mut self, tok: Tok) -> Self {
        self.color = tok;
        self
    }
    pub fn size(mut self, px: f32) -> Self {
        self.size = px;
        self
    }
    pub fn set_icon(&mut self, icon: Icon) {
        self.icon = icon;
    }
    pub fn set_color(&mut self, tok: Tok) {
        self.color = tok;
    }
}

impl Widget for IconView {
    fn name(&self) -> &'static str {
        "Icon"
    }
    fn style(&self) -> Style {
        Style::default().w(self.size).h(self.size).shrink(0.0)
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let c = cx.color(self.color);
        cx.icon(self.icon, r.x, r.y, self.size, c, None);
    }
}

/// Variante de [`Tag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKind {
    Neutral,
    Copper,
    Success,
    Danger,
}

/// Etiqueta de estado («Guardada», «3»): 20 px de alto, radio 4, texto de 12 px.
pub struct Tag {
    layout: TextLayout,
    kind: TagKind,
}

impl Tag {
    pub fn new(text: impl Into<String>, kind: TagKind) -> Self {
        Self { layout: TextLayout::new(text, type_scale::SMALL_STRONG, Overflow::Clip), kind }
    }
    pub fn set_text(&mut self, text: &str) {
        self.layout.set_text(text);
    }
    pub fn set_kind(&mut self, kind: TagKind) {
        self.kind = kind;
    }
    fn colors(&self) -> (Tok, Tok) {
        match self.kind {
            TagKind::Neutral => (Tok::Subtle, Tok::TextSecondary),
            TagKind::Copper => (Tok::CopperSubtle, Tok::CopperStrong),
            TagKind::Success => (Tok::SuccessSubtle, Tok::Success),
            TagKind::Danger => (Tok::DangerSubtle, Tok::Danger),
        }
    }
}

impl Widget for Tag {
    fn name(&self) -> &'static str {
        "Tag"
    }
    fn style(&self) -> Style {
        Style::default().h(20.0).pad_xy(6.0, 0.0).shrink(0.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        let (w, h) = self.layout.layout(ts, None);
        Size { width: w.ceil().max(8.0), height: h }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let (bg, fg) = self.colors();
        let (bg, fg) = (cx.color(bg), cx.color(fg));
        cx.fill_rrect(r, metrics::RADIUS_SM, bg);
        let (w, h) = self.layout.layout(&mut cx.res.text, None);
        cx.text(&mut self.layout, (r.x + (r.w - w) / 2.0).round(), (r.y + (r.h - h) / 2.0).round(), fg);
    }
}

/// Burbuja de ayuda emergente (la abre [`crate::Ui`] tras 600 ms de hover).
pub struct TooltipBubble {
    layout: TextLayout,
}

impl TooltipBubble {
    pub fn new(text: impl Into<String>) -> Self {
        Self { layout: TextLayout::new(text, type_scale::SMALL, Overflow::Clip) }
    }
}

impl Widget for TooltipBubble {
    fn name(&self) -> &'static str {
        "Tooltip"
    }
    fn style(&self) -> Style {
        Style::default().pad_xy(8.0, 4.0)
    }
    fn has_measure(&self) -> bool {
        true
    }
    fn measure(&mut self, ts: &mut TextSystem, _k: Size<Option<f32>>, _a: Size<AvailableSpace>) -> Size<f32> {
        let (w, h) = self.layout.layout(ts, None);
        Size { width: w.ceil(), height: h }
    }
    fn paint(&mut self, cx: &mut PaintCx<'_>, r: Rect, _st: State) {
        let (bg, fg) = (cx.color(Tok::Ink), cx.color(Tok::InkText));
        cx.fill_rrect(r, metrics::RADIUS_SM, bg);
        cx.text(&mut self.layout, r.x + 8.0, r.y + 4.0, fg);
    }
}
