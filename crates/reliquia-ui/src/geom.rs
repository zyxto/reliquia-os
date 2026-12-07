//! Geometría básica en píxeles lógicos y región sucia (*dirty rectangles*).

/// Rectángulo en píxeles lógicos, con origen arriba a la izquierda.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };

    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }

    pub fn union(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    /// Agranda (positivo) o achica (negativo) el rectángulo en todos los lados.
    pub fn inflate(&self, d: f32) -> Rect {
        Rect::new(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }

    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }

    /// Rectángulo entero que cubre a este una vez escalado (para píxeles físicos).
    pub fn to_physical(&self, scale: f32) -> IRect {
        let x0 = (self.x * scale).floor() as i32;
        let y0 = (self.y * scale).floor() as i32;
        let x1 = (self.right() * scale).ceil() as i32;
        let y1 = (self.bottom() * scale).ceil() as i32;
        IRect { x: x0, y: y0, w: (x1 - x0).max(0), h: (y1 - y0).max(0) }
    }
}

/// Rectángulo entero en píxeles físicos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn area(&self) -> i64 {
        i64::from(self.w.max(0)) * i64::from(self.h.max(0))
    }

    pub fn intersect(&self, o: &IRect) -> Option<IRect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| IRect::new(x, y, r - x, b - y))
    }

    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        IRect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }

    pub fn to_logical(&self, scale: f32) -> Rect {
        Rect::new(
            self.x as f32 / scale,
            self.y as f32 / scale,
            self.w as f32 / scale,
            self.h as f32 / scale,
        )
    }
}

/// Conjunto acotado de rectángulos sucios en píxeles físicos.
///
/// Se fusionan los que se tocan; si la lista crece más de [`DirtyRegion::MAX_RECTS`],
/// se colapsa en su unión. Así una animación de hover cuesta un rectángulo chico y
/// un cambio de tema cuesta uno grande, nunca cientos de copias a Xorg.
#[derive(Debug, Default, Clone)]
pub struct DirtyRegion {
    rects: Vec<IRect>,
}

impl DirtyRegion {
    pub const MAX_RECTS: usize = 8;

    pub fn add(&mut self, r: IRect) {
        if r.is_empty() {
            return;
        }
        let mut r = r;
        // Fusiona con todo lo que se superponga (o casi), hasta que no quede nada que fusionar.
        loop {
            let near = |a: &IRect| {
                a.x <= r.right() + 4 && r.x <= a.right() + 4 && a.y <= r.bottom() + 4 && r.y <= a.bottom() + 4
            };
            match self.rects.iter().position(near) {
                Some(i) => {
                    let o = self.rects.swap_remove(i);
                    r = r.union(&o);
                }
                None => break,
            }
        }
        self.rects.push(r);
        if self.rects.len() > Self::MAX_RECTS {
            let all = self.bounds();
            self.rects.clear();
            self.rects.push(all);
        }
    }

    pub fn bounds(&self) -> IRect {
        self.rects.iter().fold(IRect::default(), |acc, r| acc.union(r))
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn rects(&self) -> &[IRect] {
        &self.rects
    }

    pub fn clip_to(&mut self, bounds: IRect) {
        self.rects = self.rects.iter().filter_map(|r| r.intersect(&bounds)).collect();
    }

    pub fn take(&mut self) -> Vec<IRect> {
        std::mem::take(&mut self.rects)
    }

    pub fn area(&self) -> i64 {
        self.rects.iter().map(IRect::area).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_ops() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 10.0, 10.0);
        assert_eq!(a.intersect(&b), Some(Rect::new(5.0, 5.0, 5.0, 5.0)));
        assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 15.0, 15.0));
        assert!(a.contains(9.9, 0.0));
        assert!(!a.contains(10.0, 0.0));
        assert_eq!(Rect::new(0.5, 0.5, 1.0, 1.0).to_physical(2.0), IRect::new(1, 1, 2, 2));
    }

    #[test]
    fn dirty_region_merges_neighbours() {
        let mut d = DirtyRegion::default();
        d.add(IRect::new(0, 0, 10, 10));
        d.add(IRect::new(12, 0, 10, 10));
        assert_eq!(d.rects().len(), 1);
        d.add(IRect::new(100, 100, 5, 5));
        assert_eq!(d.rects().len(), 2);
        assert_eq!(d.area(), 22 * 10 + 25);
    }

    #[test]
    fn dirty_region_collapses_when_too_many() {
        let mut d = DirtyRegion::default();
        for i in 0..20 {
            d.add(IRect::new(i * 50, 0, 2, 2));
        }
        assert!(d.rects().len() <= DirtyRegion::MAX_RECTS);
        assert_eq!(d.bounds(), IRect::new(0, 0, 19 * 50 + 2, 2));
    }
}
