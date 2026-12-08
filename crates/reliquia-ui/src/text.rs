//! Texto con `cosmic-text`: shaping Unicode real, caché de glifos y medición para `taffy`.
//!
//! La base de fuentes es chica a propósito: Albert Sans va embebida en el binario
//! (es la voz del sistema, no puede faltar) y la monoespaciada y los respaldos se
//! cargan por ruta fija, mapeados en memoria. No se escanea `/usr/share/fonts`:
//! eso cuesta decenas de milisegundos y cientos de KB de metadatos al arrancar.

use std::path::Path;
use std::sync::Arc;

use cosmic_text::fontdb::{self, Source};
use cosmic_text::{
    Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Hinting, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};

/// Albert Sans (SIL OFL 1.1), fuente variable con eje `wght`.
static ALBERT_SANS: &[u8] = include_bytes!("../assets/fonts/AlbertSans-Variable.ttf");

pub const UI_FAMILY: &str = "Albert Sans";

/// Monoespaciadas, en orden de preferencia (la primera que exista gana).
const MONO_CANDIDATES: &[(&str, &str)] = &[
    ("/usr/share/fonts/truetype/cascadia-code/CascadiaCode.ttf", "Cascadia Code"),
    ("/usr/share/fonts/truetype/cascadia-code/CascadiaCode-Regular.ttf", "Cascadia Code"),
    ("/usr/share/fonts/truetype/cascadia-code/CascadiaMono.ttf", "Cascadia Mono"),
    ("/usr/share/fonts/truetype/cascadia-code/CascadiaMono-Regular.ttf", "Cascadia Mono"),
    ("/usr/share/fonts/reliquia/CascadiaCode.ttf", "Cascadia Code"),
    ("~/.local/share/fonts/CascadiaCode.ttf", "Cascadia Code"),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", "DejaVu Sans Mono"),
];

/// Respaldo para glifos que Albert Sans no tiene (flechas, griego, cirílico…).
const FALLBACK_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
];

/// Usa `Shaping::Basic` para texto latino simple (ASCII, acentos latinos y signos
/// tipográficos de la UI) y `Shaping::Advanced` (HarfRust) para cualquier escritura
/// compleja, marcas combinantes o emoji.
fn shaping_for(text: &str) -> Shaping {
    let simple = text.chars().all(|c| {
        let u = c as u32;
        (u >= 0x20 && u <= 0x024F)
            || matches!(c, '\n' | '\t' | '\u{00A0}' | '\u{2011}' | '\u{2013}' | '\u{2014}' | '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}' | '\u{2022}' | '\u{2026}' | '\u{202F}')
    });
    if simple { Shaping::Basic } else { Shaping::Advanced }
}

fn expand_home(p: &str) -> Option<std::path::PathBuf> {
    match p.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(|h| Path::new(&h).join(rest)),
        None => Some(p.into()),
    }
}

fn locale_from_env() -> String {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "es_AR".into());
    let base = raw.split(['.', '@']).next().unwrap_or("es_AR");
    if base == "C" || base == "POSIX" { "es-AR".into() } else { base.replace('_', "-") }
}

/// Estilo tipográfico en píxeles lógicos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
    pub mono: bool,
}

impl TextStyle {
    pub const fn new(size: f32, line_height: f32, weight: u16) -> Self {
        Self { size, line_height, weight, mono: false }
    }

    pub const fn mono(size: f32, line_height: f32) -> Self {
        Self { size, line_height, weight: 400, mono: true }
    }

    pub const fn with_weight(self, weight: u16) -> Self {
        Self { weight, ..self }
    }
}

/// Fuentes + caché de glifos rasterizados, compartidos por toda la ventana.
pub struct TextSystem {
    pub fonts: FontSystem,
    pub cache: SwashCache,
    scale: f32,
    mono_family: Option<String>,
    /// Se incrementa al cambiar la escala, para que cada [`TextLayout`] se reconstruya.
    generation: u32,
}

impl TextSystem {
    pub fn new(scale: f32) -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_source(Source::Binary(Arc::new(ALBERT_SANS)));
        db.set_sans_serif_family(UI_FAMILY);

        let mut mono_family = None;
        for (path, family) in MONO_CANDIDATES {
            if let Some(p) = expand_home(path).filter(|p| p.exists()) {
                if db.load_font_file(&p).is_ok() {
                    db.set_monospace_family(*family);
                    mono_family = Some((*family).to_string());
                    break;
                }
            }
        }
        for path in FALLBACK_CANDIDATES {
            if Path::new(path).exists() {
                let _ = db.load_font_file(path);
                break;
            }
        }

        Self {
            fonts: FontSystem::new_with_locale_and_db(locale_from_env(), db),
            cache: SwashCache::new(),
            scale,
            mono_family,
            generation: 0,
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn set_scale(&mut self, scale: f32) {
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            self.generation = self.generation.wrapping_add(1);
            // Los glifos rasterizados a la escala anterior ya no sirven.
            self.cache.image_cache.clear();
        }
    }

    /// Familia monoespaciada que se encontró (o `None` si se usa Albert Sans de respaldo).
    pub fn mono_family(&self) -> Option<&str> {
        self.mono_family.as_deref()
    }

    /// Suelta los glifos cacheados (se vuelven a rasterizar bajo demanda).
    pub fn trim(&mut self) {
        self.cache.image_cache.clear();
        self.cache.image_cache.shrink_to_fit();
    }
}

/// Cómo se acomoda un texto en su caja.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    /// Una línea; si no entra, termina en «…».
    Ellipsis,
    /// Corta en palabras y crece hacia abajo.
    Wrap,
    /// Una línea que nunca se recorta (campos de texto: el contenedor desplaza).
    Clip,
}

/// Un bloque de texto ya moldeado (*shaped*), listo para medir y pintar.
pub struct TextLayout {
    buffer: Buffer,
    text: String,
    style: TextStyle,
    overflow: Overflow,
    width: Option<f32>,
    generation: u32,
    needs_text: bool,
    needs_metrics: bool,
    shaped: bool,
    single_line_unclipped: bool,
    cached_size: (f32, f32),
}

impl TextLayout {
    pub fn new(text: impl Into<String>, style: TextStyle, overflow: Overflow) -> Self {
        let mut buffer = Buffer::new_empty(Metrics::new(style.size, style.line_height));
        buffer.set_hinting(Hinting::Enabled);
        Self {
            buffer,
            text: text.into(),
            style,
            overflow,
            width: None,
            generation: u32::MAX,
            needs_text: true,
            needs_metrics: true,
            shaped: false,
            single_line_unclipped: false,
            cached_size: (0.0, style.line_height),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn overflow(&self) -> Overflow {
        self.overflow
    }

    pub fn style(&self) -> TextStyle {
        self.style
    }

    /// Devuelve `true` si el texto cambió (el llamador debe pedir relayout).
    pub fn set_text(&mut self, text: &str) -> bool {
        if self.text == text {
            return false;
        }
        self.text.clear();
        self.text.push_str(text);
        self.needs_text = true;
        true
    }

    pub fn set_style(&mut self, style: TextStyle) -> bool {
        if self.style == style {
            return false;
        }
        self.style = style;
        self.needs_text = true;
        self.needs_metrics = true;
        true
    }

    fn attrs(&self, ts: &TextSystem) -> Attrs<'static> {
        let family = if self.style.mono {
            if ts.mono_family.is_some() { Family::Monospace } else { Family::SansSerif }
        } else {
            Family::SansSerif
        };
        Attrs::new().family(family).weight(Weight(self.style.weight))
    }

    /// Moldea para un ancho lógico (o sin límite) y devuelve el tamaño lógico.
    pub fn layout(&mut self, ts: &mut TextSystem, width: Option<f32>) -> (f32, f32) {
        let scale = ts.scale;
        let effective_width = match self.overflow {
            Overflow::Clip => None,
            _ => width,
        };
        let same_width = match (self.width, effective_width) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() < 0.01,
            _ => false,
        };
        let fits_without_reshaping = self.single_line_unclipped
            && match effective_width {
                None => true,
                Some(w) => self.cached_size.0 <= w - 0.5,
            };
        if self.shaped
            && self.generation == ts.generation
            && !self.needs_metrics
            && !self.needs_text
            && (same_width || fits_without_reshaping)
        {
            return self.cached_size;
        }
        if self.generation != ts.generation {
            self.generation = ts.generation;
            self.needs_metrics = true;
        }
        if self.needs_metrics {
            self.buffer.set_metrics(Metrics::new(self.style.size * scale, self.style.line_height * scale));
            let (wrap, ellipsize) = match self.overflow {
                Overflow::Wrap => (Wrap::WordOrGlyph, Ellipsize::None),
                Overflow::Ellipsis => (Wrap::None, Ellipsize::End(EllipsizeHeightLimit::Lines(1))),
                Overflow::Clip => (Wrap::None, Ellipsize::None),
            };
            self.buffer.set_wrap(wrap);
            self.buffer.set_ellipsize(ellipsize);
            self.needs_metrics = false;
        }
        if self.needs_text {
            let attrs = self.attrs(ts);
            self.buffer.set_text(&self.text, &attrs, shaping_for(&self.text), None);
            self.needs_text = false;
        }
        self.width = effective_width;
        self.buffer.set_size(self.width.map(|w| (w * scale).max(1.0)), None);
        self.buffer.shape_until_scroll(&mut ts.fonts, false);
        self.shaped = true;
        let (mw, mh) = self.measured(scale);
        self.cached_size = (mw, mh);
        let one_line = mh <= self.style.line_height * 1.1 && !self.text.contains('\n');
        let not_clipped = effective_width.is_none_or(|w| mw <= w - 0.5);
        self.single_line_unclipped = one_line && not_clipped;
        self.cached_size
    }

    fn measured(&self, scale: f32) -> (f32, f32) {
        let mut w: f32 = 0.0;
        let mut lines = 0usize;
        for run in self.buffer.layout_runs() {
            w = w.max(run.line_w);
            lines += 1;
        }
        let lines = lines.max(1) as f32;
        (w / scale, lines * self.style.line_height)
    }

    /// Ancho mínimo útil: la palabra más larga si corta líneas, casi nada si elide.
    pub fn min_content_width(&mut self, ts: &mut TextSystem) -> f32 {
        match self.overflow {
            Overflow::Ellipsis => {
                let (w, _) = self.layout(ts, None);
                w.min(self.style.size * 3.0)
            }
            Overflow::Wrap => {
                let (w, _) = self.layout(ts, Some(1.0));
                w
            }
            Overflow::Clip => self.layout(ts, None).0,
        }
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// Posición X lógica del cursor antes del byte `index` (texto de una línea).
    pub fn cursor_x(&self, ts: &TextSystem, index: usize) -> f32 {
        let scale = ts.scale;
        for run in self.buffer.layout_runs() {
            for g in run.glyphs {
                if index <= g.start {
                    return g.x / scale;
                }
                if index < g.end {
                    // Dentro de un cluster: interpolar.
                    let frac = (index - g.start) as f32 / (g.end - g.start).max(1) as f32;
                    return (g.x + g.w * frac) / scale;
                }
            }
            return run.line_w / scale;
        }
        0.0
    }

    /// Índice de byte más cercano a una X lógica (texto de una línea).
    pub fn hit_index(&self, ts: &TextSystem, x: f32) -> usize {
        let px = x * ts.scale;
        for run in self.buffer.layout_runs() {
            for g in run.glyphs {
                if px < g.x + g.w / 2.0 {
                    return g.start;
                }
            }
            return run.text.len();
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn albert_sans_is_embedded_and_measures() {
        let mut ts = TextSystem::new(1.0);
        let mut t = TextLayout::new("Conectar", TextStyle::new(13.0, 16.0, 500), Overflow::Ellipsis);
        let (w, h) = t.layout(&mut ts, None);
        // En el diseño, «Conectar» a 13 px peso 500 mide ~56 px de ancho.
        assert!((50.0..62.0).contains(&w), "ancho {w}");
        assert_eq!(h, 16.0);
    }

    #[test]
    fn wrap_grows_downwards_and_scale_is_logical() {
        let mut ts = TextSystem::new(2.0);
        let mut t = TextLayout::new(
            "El audio pasó a los auriculares. Firefox y mpv siguen sonando sin reiniciarse.",
            TextStyle::new(13.0, 18.0, 400),
            Overflow::Wrap,
        );
        let (w, h) = t.layout(&mut ts, Some(270.0));
        assert!(w <= 270.0 + 0.5, "ancho {w}");
        assert_eq!(h, 36.0, "dos líneas de 18 px como en el diseño");
    }

    #[test]
    fn cursor_and_hit_roundtrip() {
        let mut ts = TextSystem::new(1.0);
        let mut t = TextLayout::new("netbook-taller", TextStyle::new(13.0, 16.0, 400), Overflow::Clip);
        t.layout(&mut ts, None);
        let x = t.cursor_x(&ts, 7);
        assert!(x > 0.0);
        assert_eq!(t.hit_index(&ts, x + 0.5), 7);
        assert_eq!(t.hit_index(&ts, 10_000.0), "netbook-taller".len());
    }
}
