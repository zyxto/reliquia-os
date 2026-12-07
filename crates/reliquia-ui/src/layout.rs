//! Atajos para escribir estilos de `taffy` sin ruido: `row().gap(8.0).pad(16.0)`.

use taffy::{
    AlignItems, Dimension, Display, FlexDirection, FlexWrap, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Overflow, Point, Rect as TRect, Size, Style,
};

/// Fila flex con los hijos centrados verticalmente.
pub fn row() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        ..Default::default()
    }
}

/// Columna flex (los hijos se estiran al ancho).
pub fn col() -> Style {
    Style { display: Display::Flex, flex_direction: FlexDirection::Column, ..Default::default() }
}

pub trait StyleExt: Sized {
    fn gap(self, g: f32) -> Self;
    fn pad(self, p: f32) -> Self;
    /// Relleno: vertical, horizontal.
    fn pad_xy(self, x: f32, y: f32) -> Self;
    /// Relleno: arriba, derecha, abajo, izquierda (como en el diseño).
    fn pad4(self, t: f32, r: f32, b: f32, l: f32) -> Self;
    fn w(self, px: f32) -> Self;
    fn h(self, px: f32) -> Self;
    fn w_pct(self, pct: f32) -> Self;
    fn h_pct(self, pct: f32) -> Self;
    fn min_w(self, px: f32) -> Self;
    fn max_w(self, px: f32) -> Self;
    fn min_h(self, px: f32) -> Self;
    fn grow(self, g: f32) -> Self;
    fn shrink(self, s: f32) -> Self;
    fn basis(self, px: f32) -> Self;
    fn align(self, a: AlignItems) -> Self;
    fn justify(self, j: JustifyContent) -> Self;
    fn wrap(self) -> Self;
    fn hidden(self) -> Self;
    fn scroll_y(self) -> Self;
    fn margin_top(self, px: f32) -> Self;
    fn margin_left_auto(self) -> Self;
}

impl StyleExt for Style {
    fn gap(mut self, g: f32) -> Self {
        self.gap = Size { width: LengthPercentage::length(g), height: LengthPercentage::length(g) };
        self
    }
    fn pad(self, p: f32) -> Self {
        self.pad4(p, p, p, p)
    }
    fn pad_xy(self, x: f32, y: f32) -> Self {
        self.pad4(y, x, y, x)
    }
    fn pad4(mut self, t: f32, r: f32, b: f32, l: f32) -> Self {
        self.padding = TRect {
            top: LengthPercentage::length(t),
            right: LengthPercentage::length(r),
            bottom: LengthPercentage::length(b),
            left: LengthPercentage::length(l),
        };
        self
    }
    fn w(mut self, px: f32) -> Self {
        self.size.width = Dimension::length(px);
        self
    }
    fn h(mut self, px: f32) -> Self {
        self.size.height = Dimension::length(px);
        self
    }
    fn w_pct(mut self, pct: f32) -> Self {
        self.size.width = Dimension::percent(pct / 100.0);
        self
    }
    fn h_pct(mut self, pct: f32) -> Self {
        self.size.height = Dimension::percent(pct / 100.0);
        self
    }
    fn min_w(mut self, px: f32) -> Self {
        self.min_size.width = LengthPercentageAuto::length(px);
        self
    }
    fn max_w(mut self, px: f32) -> Self {
        self.max_size.width = LengthPercentageAuto::length(px);
        self
    }
    fn min_h(mut self, px: f32) -> Self {
        self.min_size.height = LengthPercentageAuto::length(px);
        self
    }
    fn grow(mut self, g: f32) -> Self {
        self.flex_grow = g;
        self
    }
    fn shrink(mut self, s: f32) -> Self {
        self.flex_shrink = s;
        self
    }
    fn basis(mut self, px: f32) -> Self {
        self.flex_basis = Dimension::length(px);
        self
    }
    fn align(mut self, a: AlignItems) -> Self {
        self.align_items = a;
        self
    }
    fn justify(mut self, j: JustifyContent) -> Self {
        self.justify_content = j;
        self
    }
    fn wrap(mut self) -> Self {
        self.flex_wrap = FlexWrap::Wrap;
        self
    }
    fn hidden(mut self) -> Self {
        self.display = Display::None;
        self
    }
    fn scroll_y(mut self) -> Self {
        self.overflow = Point { x: Overflow::Hidden, y: Overflow::Scroll };
        self.min_size.height = LengthPercentageAuto::length(0.0);
        self
    }
    fn margin_top(mut self, px: f32) -> Self {
        self.margin.top = LengthPercentageAuto::length(px);
        self
    }
    fn margin_left_auto(mut self) -> Self {
        self.margin.left = LengthPercentageAuto::auto();
        self
    }
}

pub use taffy::{AlignItems as Align, JustifyContent as Justify};
