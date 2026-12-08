//! Pintor 2D sobre `tiny-skia`, en píxeles lógicos.
//!
//! El destino guarda los píxeles en el orden que espera Xorg en un visual TrueColor
//! de 24 bits *little-endian*: **B, G, R, X**. Para no convertir cada cuadro, los
//! colores se entregan a `tiny-skia` con rojo y azul intercambiados: así el mismo
//! búfer que pinta `tiny-skia` es el segmento MIT-SHM que lee el servidor, sin copia.
//! Las capturas PNG deshacen el intercambio al exportar.

use std::rc::Rc;

use reliquia_core::theme::Color;
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, PixmapMut, Stroke, Transform};

use crate::geom::{IRect, Rect};
use crate::icons::{Icon, IconCache};
use crate::text::{TextLayout, TextSystem};
use crate::theme::{Theme, Tok, metrics};

/// Recursos compartidos por todo el pintado de una ventana.
pub struct Resources {
    pub text: TextSystem,
    pub icons: IconCache,
    shadows: ShadowCache,
}

impl Resources {
    pub fn new(scale: f32) -> Self {
        Self { text: TextSystem::new(scale), icons: IconCache::default(), shadows: ShadowCache::default() }
    }

    pub fn scale(&self) -> f32 {
        self.text.scale()
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.text.set_scale(scale);
        self.icons.clear();
        self.shadows.entries.clear();
    }

    /// Libera cachés regenerables (glifos, íconos, sombras). Útil tras cerrar un diálogo grande.
    pub fn trim(&mut self) {
        self.text.trim();
        self.icons.clear();
        self.shadows.entries.clear();
    }
}

#[inline]
fn sk(c: Color) -> tiny_skia::Color {
    // Intercambio R↔B: el búfer es BGRX (ver doc del módulo).
    tiny_skia::Color::from_rgba8(c.b, c.g, c.r, c.a)
}

#[inline]
fn mul255(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

/// Caja de recorte en coordenadas del destino: (x0, y0, x1, y1), exclusiva a la derecha/abajo.
type Clip = (i32, i32, i32, i32);

/// Mezcla *source-over* de una máscara de cobertura teñida con `color`, sobre BGRA premultiplicado.
#[allow(clippy::too_many_arguments)]
fn blend_mask(dst: &mut [u8], dw: i32, clip: Clip, x: i32, y: i32, w: i32, h: i32, mask: &[u8], color: Color) {
    if color.a == 0 {
        return;
    }
    let x0 = x.max(clip.0);
    let y0 = y.max(clip.1);
    let x1 = (x + w).min(clip.2);
    let y1 = (y + h).min(clip.3);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let (cb, cg, cr, ca) = (u32::from(color.b), u32::from(color.g), u32::from(color.r), u32::from(color.a));
    let opaque_color = color.a == 255;
    let solid_px = [color.b, color.g, color.r, 255];
    for py in y0..y1 {
        let mrow = ((py - y) * w) as usize;
        let drow = (py * dw) as usize * 4;
        let mslice = &mask[mrow + (x0 - x) as usize..mrow + (x1 - x) as usize];
        let dslice = &mut dst[drow + x0 as usize * 4..drow + x1 as usize * 4];
        for (&cov_u8, d) in mslice.iter().zip(dslice.chunks_exact_mut(4)) {
            if cov_u8 == 0 {
                continue;
            }
            if opaque_color && cov_u8 == 255 {
                d.copy_from_slice(&solid_px);
                continue;
            }
            let cov = u32::from(cov_u8);
            let a = if opaque_color { cov } else { mul255(cov, ca) };
            let inv = 255 - a;
            d[0] = (mul255(cb, a) + mul255(u32::from(d[0]), inv)) as u8;
            d[1] = (mul255(cg, a) + mul255(u32::from(d[1]), inv)) as u8;
            d[2] = (mul255(cr, a) + mul255(u32::from(d[2]), inv)) as u8;
            d[3] = (a + mul255(u32::from(d[3]), inv)) as u8;
        }
    }
}

/// Mezcla una imagen RGBA sin premultiplicar (glifos a color, p. ej. emoji).
#[allow(clippy::too_many_arguments)]
fn blend_rgba(dst: &mut [u8], dw: i32, clip: Clip, x: i32, y: i32, w: i32, h: i32, src: &[u8]) {
    let x0 = x.max(clip.0);
    let y0 = y.max(clip.1);
    let x1 = (x + w).min(clip.2);
    let y1 = (y + h).min(clip.3);
    for py in y0..y1 {
        for px in x0..x1 {
            let s = (((py - y) * w + (px - x)) * 4) as usize;
            let a = u32::from(src[s + 3]);
            if a == 0 {
                continue;
            }
            let i = ((py * dw + px) * 4) as usize;
            let inv = 255 - a;
            dst[i] = (mul255(u32::from(src[s + 2]), a) + mul255(u32::from(dst[i]), inv)) as u8;
            dst[i + 1] = (mul255(u32::from(src[s + 1]), a) + mul255(u32::from(dst[i + 1]), inv)) as u8;
            dst[i + 2] = (mul255(u32::from(src[s]), a) + mul255(u32::from(dst[i + 2]), inv)) as u8;
            dst[i + 3] = (a + mul255(u32::from(dst[i + 3]), inv)) as u8;
        }
    }
}

/// Compone una capa BGRA premultiplicada sobre el destino (*source-over*).
fn composite(dst: &mut [u8], dw: i32, src: &[u8], sw: i32, sh: i32, x: i32, y: i32) {
    for row in 0..sh {
        let d0 = (((y + row) * dw + x) * 4) as usize;
        let s0 = (row * sw * 4) as usize;
        let n = (sw * 4) as usize;
        for (d, s) in dst[d0..d0 + n].chunks_exact_mut(4).zip(src[s0..s0 + n].chunks_exact(4)) {
            let a = u32::from(s[3]);
            if a == 0 {
                continue;
            }
            if a == 255 {
                d.copy_from_slice(s);
                continue;
            }
            let inv = 255 - a;
            for k in 0..4 {
                d[k] = (u32::from(s[k]) + mul255(u32::from(d[k]), inv)) as u8;
            }
        }
    }
}

/// Radios por esquina: arriba-izq, arriba-der, abajo-der, abajo-izq.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radii(pub f32, pub f32, pub f32, pub f32);

impl Radii {
    pub const fn all(r: f32) -> Self {
        Self(r, r, r, r)
    }
}

fn rrect_path(r: Rect, radii: Radii) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 {
        return None;
    }
    let max = (r.w.min(r.h)) / 2.0;
    let Radii(tl, tr, br, bl) = radii;
    let (tl, tr, br, bl) = (tl.clamp(0.0, max), tr.clamp(0.0, max), br.clamp(0.0, max), bl.clamp(0.0, max));
    const K: f32 = 0.552_284_8;
    let (x, y, rr, b) = (r.x, r.y, r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(x + tl, y);
    pb.line_to(rr - tr, y);
    if tr > 0.0 {
        pb.cubic_to(rr - tr + tr * K, y, rr, y + tr - tr * K, rr, y + tr);
    }
    pb.line_to(rr, b - br);
    if br > 0.0 {
        pb.cubic_to(rr, b - br + br * K, rr - br + br * K, b, rr - br, b);
    }
    pb.line_to(x + bl, b);
    if bl > 0.0 {
        pb.cubic_to(x + bl - bl * K, b, x, b - bl + bl * K, x, b - bl);
    }
    pb.line_to(x, y + tl);
    if tl > 0.0 {
        pb.cubic_to(x, y + tl - tl * K, x + tl - tl * K, y, x + tl, y);
    }
    pb.close();
    pb.finish()
}

// ---------------------------------------------------------------------------------------------
// Sombra: máscara desenfocada con 3 pasadas de caja (≈ gaussiana), cacheada por tamaño.
// ---------------------------------------------------------------------------------------------

struct ShadowMask {
    w: i32,
    h: i32,
    pad: i32,
    data: Vec<u8>,
}

#[derive(Default)]
struct ShadowCache {
    entries: Vec<((i32, i32, u32, u32), Rc<ShadowMask>)>,
}

impl ShadowCache {
    const CAP: usize = 6;

    fn get(&mut self, w: i32, h: i32, radius: f32, blur: f32) -> Rc<ShadowMask> {
        let key = (w, h, (radius * 16.0) as u32, (blur * 16.0) as u32);
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let e = self.entries.remove(pos);
            self.entries.push(e);
            return self.entries.last().map(|(_, m)| m.clone()).expect("recién insertada");
        }
        let mask = Rc::new(build_shadow(w, h, radius, blur));
        if self.entries.len() >= Self::CAP {
            self.entries.remove(0);
        }
        self.entries.push((key, mask.clone()));
        mask
    }
}

fn box_blur(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let div = (2 * r + 1) as u32;
    let half = div / 2;
    if horizontal {
        for o in 0..h {
            let srow = &src[o * w..(o + 1) * w];
            let drow = &mut dst[o * w..(o + 1) * w];
            let mut sum: u32 = 0;
            for &v in &srow[..=r.min(w.saturating_sub(1))] {
                sum += u32::from(v);
            }
            for i in 0..w {
                drow[i] = ((sum + half) / div) as u8;
                let add = i + r + 1;
                if add < w {
                    sum += u32::from(srow[add]);
                }
                if i >= r {
                    sum -= u32::from(srow[i - r]);
                }
            }
        }
    } else {
        for o in 0..w {
            let mut sum: u32 = 0;
            for i in 0..=r.min(h.saturating_sub(1)) {
                sum += u32::from(src[i * w + o]);
            }
            for i in 0..h {
                dst[i * w + o] = ((sum + half) / div) as u8;
                let add = i + r + 1;
                if add < h {
                    sum += u32::from(src[add * w + o]);
                }
                if i >= r {
                    sum -= u32::from(src[(i - r) * w + o]);
                }
            }
        }
    }
}

fn build_shadow(w: i32, h: i32, radius: f32, blur: f32) -> ShadowMask {
    // CSS/Figma: desenfoque B ⇒ sigma = B/2. Tres cajas de ancho ≈ sqrt(12σ²/3 + 1).
    let sigma = (blur / 2.0).max(0.5);
    let box_r = (((12.0 * sigma * sigma / 3.0) + 1.0).sqrt() / 2.0).floor().max(1.0) as usize;
    let pad = (box_r * 3 + 1) as i32;
    let (mw, mh) = ((w + 2 * pad).max(1) as usize, (h + 2 * pad).max(1) as usize);
    let mut data = vec![0u8; mw * mh];
    if let (Some(mut pm), Some(path)) = (
        Pixmap::new(mw as u32, mh as u32),
        rrect_path(Rect::new(pad as f32, pad as f32, w as f32, h as f32), Radii::all(radius)),
    ) {
        let mut paint = Paint::default();
        paint.set_color(tiny_skia::Color::BLACK);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        for (d, px) in data.iter_mut().zip(pm.data().chunks_exact(4)) {
            *d = px[3];
        }
    }
    let mut tmp = vec![0u8; mw * mh];
    for _ in 0..3 {
        box_blur(&data, &mut tmp, mw, mh, box_r, true);
        box_blur(&tmp, &mut data, mw, mh, box_r, false);
    }
    ShadowMask { w: mw as i32, h: mh as i32, pad, data }
}

// ---------------------------------------------------------------------------------------------

/// Contexto de pintado: un destino (ventana entera o un rectángulo sucio) + recursos + tema.
///
/// El recorte se aplica por primitiva: texto, íconos, sombras y rectángulos se cortan
/// al vuelo; solo una forma curva que cruza el borde del recorte se pinta en una capa
/// del tamaño de su parte visible. Ninguna capa del tamaño de la ventana.
pub struct PaintCx<'a> {
    target: PixmapMut<'a>,
    /// Coordenadas físicas de ventana del píxel (0,0) del destino.
    origin: (i32, i32),
    scale: f32,
    /// Recorte vigente, en coordenadas físicas de ventana (siempre dentro del destino).
    clip: IRect,
    pub res: &'a mut Resources,
    pub theme: &'a Theme,
}

impl<'a> PaintCx<'a> {
    pub fn new(target: PixmapMut<'a>, origin: (i32, i32), res: &'a mut Resources, theme: &'a Theme) -> Self {
        let scale = res.scale();
        let clip = IRect::new(origin.0, origin.1, target.width() as i32, target.height() as i32);
        Self { target, origin, scale, clip, res, theme }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn color(&self, tok: Tok) -> Color {
        self.theme.color(tok)
    }

    /// Área física (coordenadas de ventana) que cubre este destino.
    pub fn bounds(&self) -> IRect {
        IRect::new(self.origin.0, self.origin.1, self.target.width() as i32, self.target.height() as i32)
    }

    /// Rectángulo lógico que todavía se puede manchar (destino ∩ recorte).
    pub fn visible(&self) -> Rect {
        self.clip.to_logical(self.scale)
    }

    fn local_clip(&self) -> Clip {
        let (ox, oy) = self.origin;
        (self.clip.x - ox, self.clip.y - oy, self.clip.right() - ox, self.clip.bottom() - oy)
    }

    fn transform(&self) -> Transform {
        Transform::from_row(self.scale, 0.0, 0.0, self.scale, -self.origin.0 as f32, -self.origin.1 as f32)
    }

    fn paint(color: Color) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color(sk(color));
        p.anti_alias = true;
        p
    }

    /// Ejecuta una operación de `tiny-skia` respetando el recorte.
    fn draw_shape(&mut self, bounds: Rect, op: impl FnOnce(&mut PixmapMut<'_>, Transform)) {
        let b = bounds.inflate(1.0).to_physical(self.scale);
        let Some(area) = b.intersect(&self.clip) else { return };
        if self.clip == self.bounds() || area == b {
            let t = self.transform();
            op(&mut self.target, t);
            return;
        }
        // La forma cruza el borde del recorte: capa del tamaño de su parte visible.
        let Some(mut layer) = Pixmap::new(area.w as u32, area.h as u32) else { return };
        let t = Transform::from_row(self.scale, 0.0, 0.0, self.scale, -area.x as f32, -area.y as f32);
        op(&mut layer.as_mut(), t);
        let dw = self.target.width() as i32;
        composite(self.target.data_mut(), dw, layer.data(), area.w, area.h, area.x - self.origin.0, area.y - self.origin.1);
    }

    pub fn clear(&mut self, color: Color) {
        let b = self.visible();
        self.fill_rect(b, color);
    }

    pub fn fill_rect(&mut self, r: Rect, color: Color) {
        if color.a == 0 || r.is_empty() {
            return;
        }
        let s = self.scale;
        let aligned = [r.x * s, r.y * s, r.w * s, r.h * s].iter().all(|v| v.fract() == 0.0);
        if !aligned {
            if let Some(rect) = tiny_skia::Rect::from_xywh(r.x, r.y, r.w, r.h) {
                let paint = Self::paint(color);
                self.draw_shape(r, |pm, t| pm.fill_rect(rect, &paint, t, None));
            }
            return;
        }
        // Rectángulo alineado a la grilla: relleno directo, sin rasterizador.
        let Some(area) = r.to_physical(s).intersect(&self.clip) else { return };
        let (ox, oy) = self.origin;
        let dw = self.target.width() as usize;
        let data = self.target.data_mut();
        let a = u32::from(color.a);
        let px = [
            mul255(u32::from(color.b), a) as u8,
            mul255(u32::from(color.g), a) as u8,
            mul255(u32::from(color.r), a) as u8,
            color.a,
        ];
        let px32 = u32::from_ne_bytes(px);
        for y in area.y..area.bottom() {
            let row = ((y - oy) as usize * dw + (area.x - ox) as usize) * 4;
            let span = &mut data[row..row + area.w as usize * 4];
            if color.a == 255 {
                // SAFETY: `span` tiene longitud múltiplo de 4 y alineación de píxeles BGRA (4 bytes).
                let (prefix, middle, suffix) = unsafe { span.align_to_mut::<u32>() };
                if prefix.is_empty() && suffix.is_empty() {
                    middle.fill(px32);
                } else {
                    for d in span.chunks_exact_mut(4) {
                        d.copy_from_slice(&px);
                    }
                }
            } else {
                let inv = 255 - a;
                for d in span.chunks_exact_mut(4) {
                    for k in 0..4 {
                        d[k] = (u32::from(px[k]) + mul255(u32::from(d[k]), inv)) as u8;
                    }
                }
            }
        }
    }

    pub fn fill_rrect(&mut self, r: Rect, radius: f32, color: Color) {
        self.fill_rrect_radii(r, Radii::all(radius), color);
    }

    pub fn fill_rrect_radii(&mut self, r: Rect, radii: Radii, color: Color) {
        if color.a == 0 {
            return;
        }
        if radii == Radii::all(0.0) {
            self.fill_rect(r, color);
            return;
        }
        if let Some(path) = rrect_path(r, radii) {
            let paint = Self::paint(color);
            self.draw_shape(r, |pm, t| pm.fill_path(&path, &paint, FillRule::Winding, t, None));
        }
    }

    /// Borde interior (como los trazos «inside» del diseño).
    pub fn stroke_rrect(&mut self, r: Rect, radius: f32, width: f32, color: Color) {
        if color.a == 0 || width <= 0.0 {
            return;
        }
        let inset = r.inflate(-width / 2.0);
        if let Some(path) = rrect_path(inset, Radii::all((radius - width / 2.0).max(0.0))) {
            let stroke = Stroke { width, ..Stroke::default() };
            let paint = Self::paint(color);
            self.draw_shape(r, |pm, t| pm.stroke_path(&path, &paint, &stroke, t, None));
        }
    }

    /// Relleno + borde de 1 px, el caso de casi todas las superficies.
    pub fn frame(&mut self, r: Rect, radius: f32, fill: Option<Color>, border: Option<Color>) {
        if let Some(f) = fill {
            self.fill_rrect(r, radius, f);
        }
        if let Some(b) = border {
            self.stroke_rrect(r, radius, 1.0, b);
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let paint = Self::paint(color);
            let b = Rect::new(cx - radius, cy - radius, 2.0 * radius, 2.0 * radius);
            self.draw_shape(b, |pm, t| pm.fill_path(&path, &paint, FillRule::Winding, t, None));
        }
    }

    pub fn stroke_circle(&mut self, cx: f32, cy: f32, radius: f32, width: f32, color: Color) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius - width / 2.0) {
            let stroke = Stroke { width, ..Stroke::default() };
            let paint = Self::paint(color);
            let b = Rect::new(cx - radius, cy - radius, 2.0 * radius, 2.0 * radius);
            self.draw_shape(b, |pm, t| pm.stroke_path(&path, &paint, &stroke, t, None));
        }
    }

    /// La sombra del sistema (y = 6, desenfoque 20) bajo una superficie flotante.
    pub fn shadow(&mut self, r: Rect, radius: f32) {
        let c = self.color(Tok::Shadow);
        self.shadow_ex(r, radius, metrics::SHADOW_Y, metrics::SHADOW_BLUR, c);
    }

    pub fn shadow_ex(&mut self, r: Rect, radius: f32, dy: f32, blur: f32, color: Color) {
        let s = self.scale;
        let w = (r.w * s).round() as i32;
        let h = (r.h * s).round() as i32;
        if w <= 0 || h <= 0 {
            return;
        }
        let mask = self.res.shadows.get(w, h, radius * s, blur * s);
        let x = (r.x * s).round() as i32 - mask.pad - self.origin.0;
        let y = ((r.y + dy) * s).round() as i32 - mask.pad - self.origin.1;
        let dw = self.target.width() as i32;
        let clip = self.local_clip();
        blend_mask(self.target.data_mut(), dw, clip, x, y, mask.w, mask.h, &mask.data, color);
    }

    /// Pinta un texto con su esquina superior izquierda en (x, y) lógicos.
    pub fn text(&mut self, layout: &mut TextLayout, x: f32, y: f32, color: Color) {
        let s = self.scale;
        let ox = (x * s).round() as i32 - self.origin.0;
        let oy = (y * s).round() as i32 - self.origin.1;
        let dw = self.target.width() as i32;
        let clip = self.local_clip();
        let TextSystem { fonts, cache, .. } = &mut self.res.text;
        let data = self.target.data_mut();
        for run in layout.buffer().layout_runs() {
            let top = oy + run.line_top as i32;
            if top > clip.3 || top + run.line_height as i32 + 4 < clip.1 {
                continue;
            }
            for glyph in run.glyphs {
                let mut phys = glyph.physical((0.0, 0.0), 1.0);
                // Con hinting activado y máscaras en escala de grises, alinear a bin 0
                // evita rasterizar 4 variantes subpíxel del mismo glifo en el arranque.
                phys.cache_key.x_bin = cosmic_text::SubpixelBin::Zero;
                phys.cache_key.y_bin = cosmic_text::SubpixelBin::Zero;
                let Some(img) = cache.get_image(fonts, phys.cache_key) else { continue };
                let gx = ox + phys.x + img.placement.left;
                if gx > clip.2 {
                    break;
                }
                let gy = oy + run.line_y as i32 + phys.y - img.placement.top;
                let (gw, gh) = (img.placement.width as i32, img.placement.height as i32);
                match img.content {
                    cosmic_text::SwashContent::Mask => blend_mask(data, dw, clip, gx, gy, gw, gh, &img.data, color),
                    cosmic_text::SwashContent::Color => blend_rgba(data, dw, clip, gx, gy, gw, gh, &img.data),
                    cosmic_text::SwashContent::SubpixelMask => {
                        let m: Vec<u8> = img.data.chunks_exact(4).map(|p| p[1]).collect();
                        blend_mask(data, dw, clip, gx, gy, gw, gh, &m, color);
                    }
                }
            }
        }
    }

    /// Ícono de `size` px lógicos con su esquina en (x, y). `dim` tiñe la parte apagada.
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, color: Color, dim: Option<Color>) {
        let s = self.scale;
        let px = (size * s).round().max(1.0) as u32;
        let ox = (x * s).round() as i32 - self.origin.0;
        let oy = (y * s).round() as i32 - self.origin.1;
        let dw = self.target.width() as i32;
        let clip = self.local_clip();
        if ox >= clip.2 || oy >= clip.3 || ox + px as i32 <= clip.0 || oy + px as i32 <= clip.1 {
            return;
        }
        let dim = dim.unwrap_or_else(|| self.theme.color(Tok::BorderStrong));
        let mask = self.res.icons.get(icon, px);
        let data = self.target.data_mut();
        if let Some(sec) = &mask.secondary {
            blend_mask(data, dw, clip, ox, oy, px as i32, px as i32, sec, dim);
        }
        blend_mask(data, dw, clip, ox, oy, px as i32, px as i32, &mask.primary, color);
    }

    /// Ícono centrado en un rectángulo.
    pub fn icon_centered(&mut self, icon: Icon, r: Rect, size: f32, color: Color) {
        let (cx, cy) = r.center();
        self.icon(icon, (cx - size / 2.0).round(), (cy - size / 2.0).round(), size, color, None);
    }

    /// Pinta lo que haga `f` recortado a `clip`.
    pub fn with_clip(&mut self, clip: Rect, f: impl FnOnce(&mut PaintCx<'_>)) {
        let phys = clip.to_physical(self.scale);
        let Some(area) = phys.intersect(&self.clip) else { return };
        let saved = std::mem::replace(&mut self.clip, area);
        f(self);
        self.clip = saved;
    }
}

/// Convierte un búfer BGRA premultiplicado (el del pintor) en PNG.
pub fn encode_png_bgra(data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut rgba = data.to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let pm = Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(width, height)?)?;
    pm.encode_png().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use reliquia_core::theme::ThemeMode;

    #[test]
    fn fills_land_in_bgra_order() {
        let mut res = Resources::new(1.0);
        let theme = Theme::new(ThemeMode::Light);
        let mut pm = Pixmap::new(8, 8).unwrap();
        {
            let mut cx = PaintCx::new(pm.as_mut(), (0, 0), &mut res, &theme);
            cx.fill_rect(Rect::new(0.0, 0.0, 8.0, 8.0), Color::hex(0xB4540C));
        }
        // Cobre #B4540C ⇒ bytes B=0x0C, G=0x54, R=0xB4.
        assert_eq!(&pm.data()[0..4], &[0x0C, 0x54, 0xB4, 0xFF]);
    }

    #[test]
    fn clip_layer_does_not_leak_outside() {
        let mut res = Resources::new(1.0);
        let theme = Theme::new(ThemeMode::Light);
        let mut pm = Pixmap::new(20, 20).unwrap();
        {
            let mut cx = PaintCx::new(pm.as_mut(), (0, 0), &mut res, &theme);
            cx.with_clip(Rect::new(5.0, 5.0, 10.0, 10.0), |cx| {
                cx.fill_rect(Rect::new(0.0, 0.0, 20.0, 20.0), Color::hex(0xFF0000));
            });
        }
        assert_eq!(pm.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(pm.pixel(10, 10).unwrap().alpha(), 255);
        assert_eq!(pm.pixel(15, 15).unwrap().alpha(), 0);
    }

    #[test]
    fn shadow_is_soft_and_offset() {
        let m = build_shadow(100, 60, 10.0, 20.0);
        let center = m.data[((m.pad + 30) * m.w + m.pad + 50) as usize];
        let corner = m.data[0];
        assert!(center > 240, "centro {center}");
        assert_eq!(corner, 0);
    }

    #[test]
    fn origin_offsets_drawing() {
        let mut res = Resources::new(1.0);
        let theme = Theme::new(ThemeMode::Light);
        let mut pm = Pixmap::new(10, 10).unwrap();
        {
            // El destino representa el área (100,100)-(110,110) de la ventana.
            let mut cx = PaintCx::new(pm.as_mut(), (100, 100), &mut res, &theme);
            cx.fill_rect(Rect::new(105.0, 105.0, 2.0, 2.0), Color::hex(0x00FF00));
        }
        assert_eq!(pm.pixel(5, 5).unwrap().alpha(), 255);
        assert_eq!(pm.pixel(4, 4).unwrap().alpha(), 0);
    }
}
