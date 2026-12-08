//! Íconos SVG del diseño (trazo de 1,5 px sobre grilla de 16), rasterizados directo sobre `tiny-skia`.
//!
//! Cada ícono se rasteriza **una vez por tamaño físico** a una máscara de cobertura
//! (1 byte por píxel) y se tiñe al pintar, así el mismo bitmap sirve para tinta,
//! cobre o texto secundario y para los dos temas. Los íconos de dos tonos (Wi‑Fi
//! con barras apagadas) guardan una segunda máscara para la parte tenue.
//!
//! El parser vectorial integrado maneja directamente `<path>` SVG (`M/L/H/V/C/Q/Z`,
//! `transform`, `fill`, `stroke`, `stroke-width`, `linecap`, `linejoin`, `viewBox`)
//! sin arrastrar `usvg`/`roxmltree`/`filtra`/`fearless_simd` en el binario multi-call.
//! Si se habilita la feature opcional `full-svg`, delega el rasterizado en `resvg`.

use std::collections::HashMap;

/// Color del trazo principal en los SVG exportados de FigCraft (`texto/principal`).
const PRIMARY_INK: &str = "#1A1917";
/// Color de la parte apagada en los íconos de dos tonos (`borde/fuerte`).
const SECONDARY_INK: &str = "#C4C0B8";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Check,
    ChevronDown,
    ChevronRight,
    Close,
    Minus,
    Search,
    Lock,
    Eye,
    Volume,
    Headphones,
    Shield,
    Info,
    WifiStrong,
    WifiMedium,
    WifiWeak,
    Menu,
    ArrowLeft,
}

impl Icon {
    pub const ALL: [Icon; 17] = [
        Icon::Check,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::Close,
        Icon::Minus,
        Icon::Search,
        Icon::Lock,
        Icon::Eye,
        Icon::Volume,
        Icon::Headphones,
        Icon::Shield,
        Icon::Info,
        Icon::WifiStrong,
        Icon::WifiMedium,
        Icon::WifiWeak,
        Icon::Menu,
        Icon::ArrowLeft,
    ];

    pub fn svg(self) -> &'static str {
        match self {
            Icon::Check => include_str!("../assets/icons/check.svg"),
            Icon::ChevronDown => include_str!("../assets/icons/chevron-abajo.svg"),
            Icon::ChevronRight => include_str!("../assets/icons/chevron-derecha.svg"),
            Icon::Close => include_str!("../assets/icons/cerrar.svg"),
            Icon::Minus => include_str!("../assets/icons/menos.svg"),
            Icon::Search => include_str!("../assets/icons/buscar.svg"),
            Icon::Lock => include_str!("../assets/icons/candado.svg"),
            Icon::Eye => include_str!("../assets/icons/ojo.svg"),
            Icon::Volume => include_str!("../assets/icons/volumen.svg"),
            Icon::Headphones => include_str!("../assets/icons/auriculares.svg"),
            Icon::Shield => include_str!("../assets/icons/escudo.svg"),
            Icon::Info => include_str!("../assets/icons/info.svg"),
            Icon::WifiStrong => include_str!("../assets/icons/wifi-fuerte.svg"),
            Icon::WifiMedium => include_str!("../assets/icons/wifi-media.svg"),
            Icon::WifiWeak => include_str!("../assets/icons/wifi-debil.svg"),
            Icon::Menu => include_str!("../assets/icons/menu.svg"),
            Icon::ArrowLeft => include_str!("../assets/icons/flecha-izquierda.svg"),
        }
    }

    /// Ícono de Wi‑Fi para una intensidad de señal 0–100.
    pub fn wifi_for_signal(strength: u8) -> Icon {
        match strength {
            67..=u8::MAX => Icon::WifiStrong,
            34..=66 => Icon::WifiMedium,
            _ => Icon::WifiWeak,
        }
    }
}

/// Máscara de cobertura de un ícono a un tamaño físico dado.
pub struct IconMask {
    pub size: u32,
    pub primary: Vec<u8>,
    pub secondary: Option<Vec<u8>>,
}

#[cfg(feature = "full-svg")]
fn rasterize(svg: &str, size: u32) -> Option<Vec<u8>> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt, &resvg::usvg::Resolvers::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let s = size as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pixmap.as_mut());
    Some(pixmap.data().chunks_exact(4).map(|px| px[3]).collect())
}

#[cfg(not(feature = "full-svg"))]
fn rasterize(svg: &str, size: u32) -> Option<Vec<u8>> {
    use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Pixmap, Stroke, Transform};

    let mut pixmap = Pixmap::new(size, size)?;
    let view_w = parse_svg_view_width(svg).unwrap_or(16.0);
    let scale = size as f32 / view_w.max(1.0);
    let root_tf = Transform::from_scale(scale, scale);

    // Excluir cualquier bloque <defs>...</defs> (p. ej. <clipPath><path .../></clipPath>).
    let body = strip_defs(svg);
    let mut rest = body.as_str();
    while let Some(pos) = rest.find("<path") {
        rest = &rest[pos + 5..];
        let Some(end) = rest.find('>') else { break };
        let attrs = &rest[..end];
        rest = &rest[end + 1..];

        let Some(d) = extract_attr(attrs, "d") else { continue };
        let Some(path) = parse_svg_path(d) else { continue };
        let local_tf = extract_attr(attrs, "transform").and_then(parse_svg_transform).unwrap_or_default();
        let tf = root_tf.pre_concat(local_tf);

        let mut paint = Paint::default();
        paint.set_color(Color::BLACK);
        paint.anti_alias = true;

        let fill = extract_attr(attrs, "fill");
        if fill.is_some_and(|v| v != "none") {
            pixmap.fill_path(&path, &paint, FillRule::Winding, tf, None);
        }

        let stroke_attr = extract_attr(attrs, "stroke");
        if stroke_attr.is_some_and(|v| v != "none") {
            let mut stroke = Stroke {
                width: extract_attr(attrs, "stroke-width").and_then(|v| v.parse().ok()).unwrap_or(1.0),
                ..Stroke::default()
            };
            stroke.line_cap = match extract_attr(attrs, "stroke-linecap") {
                Some("round") => LineCap::Round,
                Some("square") => LineCap::Square,
                _ => LineCap::Butt,
            };
            stroke.line_join = match extract_attr(attrs, "stroke-linejoin") {
                Some("round") => LineJoin::Round,
                Some("bevel") => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
            pixmap.stroke_path(&path, &paint, &stroke, tf, None);
        }
    }
    Some(pixmap.data().chunks_exact(4).map(|px| px[3]).collect())
}

#[cfg(not(feature = "full-svg"))]
fn strip_defs(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(start) = rest.find("<defs") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start..].find("</defs>") {
            rest = &rest[start + end + 7..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(not(feature = "full-svg"))]
fn extract_attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let nbytes = name.as_bytes();
    let mut i = 0;
    while i + nbytes.len() + 2 <= bytes.len() {
        let boundary_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if boundary_ok && &bytes[i..i + nbytes.len()] == nbytes && bytes[i + nbytes.len()] == b'=' {
            let q = bytes[i + nbytes.len() + 1];
            if q == b'"' || q == b'\'' {
                let start = i + nbytes.len() + 2;
                if let Some(rel_end) = attrs[start..].find(q as char) {
                    return Some(&attrs[start..start + rel_end]);
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg(not(feature = "full-svg"))]
fn parse_svg_view_width(svg: &str) -> Option<f32> {
    let start = svg.find("<svg")?;
    let end = svg[start..].find('>')?;
    let attrs = &svg[start..start + end];
    if let Some(vb) = extract_attr(attrs, "viewBox") {
        let mut nums = vb.split(|c: char| c.is_ascii_whitespace() || c == ',').filter(|s| !s.is_empty());
        let _x: f32 = nums.next()?.parse().ok()?;
        let _y: f32 = nums.next()?.parse().ok()?;
        return nums.next()?.parse().ok();
    }
    extract_attr(attrs, "width")?.trim_end_matches("px").parse().ok()
}

#[cfg(not(feature = "full-svg"))]
fn parse_svg_transform(s: &str) -> Option<tiny_skia::Transform> {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("matrix(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<f32> = inner
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .filter_map(|t| t.parse().ok())
            .collect();
        if nums.len() == 6 {
            return Some(tiny_skia::Transform::from_row(nums[0], nums[1], nums[2], nums[3], nums[4], nums[5]));
        }
    } else if let Some(inner) = s.strip_prefix("translate(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<f32> = inner
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .filter_map(|t| t.parse().ok())
            .collect();
        if !nums.is_empty() {
            return Some(tiny_skia::Transform::from_translate(nums[0], nums.get(1).copied().unwrap_or(0.0)));
        }
    }
    None
}

#[cfg(not(feature = "full-svg"))]
fn parse_svg_path(d: &str) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    let bytes = d.as_bytes();
    let mut i = 0;

    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
            *i += 1;
        }
    };
    let next_f32 = |i: &mut usize| -> Option<f32> {
        skip_ws(i);
        if *i >= bytes.len() {
            return None;
        }
        let start = *i;
        if bytes[*i] == b'+' || bytes[*i] == b'-' {
            *i += 1;
        }
        let mut saw_digit = false;
        while *i < bytes.len() && bytes[*i].is_ascii_digit() {
            *i += 1;
            saw_digit = true;
        }
        if *i < bytes.len() && bytes[*i] == b'.' {
            *i += 1;
            while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                *i += 1;
                saw_digit = true;
            }
        }
        if !saw_digit {
            *i = start;
            return None;
        }
        if *i < bytes.len() && (bytes[*i] == b'e' || bytes[*i] == b'E') {
            let exp_start = *i;
            *i += 1;
            if *i < bytes.len() && (bytes[*i] == b'+' || bytes[*i] == b'-') {
                *i += 1;
            }
            let d0 = *i;
            while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                *i += 1;
            }
            if *i == d0 {
                *i = exp_start;
            }
        }
        d[start..*i].parse().ok()
    };

    let (mut cx, mut cy) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    let mut cmd = 0u8;

    while {
        skip_ws(&mut i);
        i < bytes.len()
    } {
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
        } else if cmd == 0 {
            break;
        }
        match cmd {
            b'M' | b'm' => {
                let rel = cmd == b'm';
                let (Some(x), Some(y)) = (next_f32(&mut i), next_f32(&mut i)) else { break };
                cx = if rel { cx + x } else { x };
                cy = if rel { cy + y } else { y };
                sx = cx;
                sy = cy;
                pb.move_to(cx, cy);
                // Pares adicionales después de M/m se tratan como L/l según la spec SVG.
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let rel = cmd == b'l';
                let (Some(x), Some(y)) = (next_f32(&mut i), next_f32(&mut i)) else { break };
                cx = if rel { cx + x } else { x };
                cy = if rel { cy + y } else { y };
                pb.line_to(cx, cy);
            }
            b'H' | b'h' => {
                let rel = cmd == b'h';
                let Some(x) = next_f32(&mut i) else { break };
                cx = if rel { cx + x } else { x };
                pb.line_to(cx, cy);
            }
            b'V' | b'v' => {
                let rel = cmd == b'v';
                let Some(y) = next_f32(&mut i) else { break };
                cy = if rel { cy + y } else { y };
                pb.line_to(cx, cy);
            }
            b'C' | b'c' => {
                let rel = cmd == b'c';
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                ) else {
                    break;
                };
                let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
                pb.cubic_to(ox + x1, oy + y1, ox + x2, oy + y2, ox + x, oy + y);
                cx = ox + x;
                cy = oy + y;
            }
            b'Q' | b'q' => {
                let rel = cmd == b'q';
                let (Some(x1), Some(y1), Some(x), Some(y)) =
                    (next_f32(&mut i), next_f32(&mut i), next_f32(&mut i), next_f32(&mut i))
                else {
                    break;
                };
                let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
                pb.quad_to(ox + x1, oy + y1, ox + x, oy + y);
                cx = ox + x;
                cy = oy + y;
            }
            b'Z' | b'z' => {
                pb.close();
                cx = sx;
                cy = sy;
                cmd = 0;
            }
            _ => break,
        }
    }
    pb.finish()
}

#[derive(Default)]
pub struct IconCache {
    map: HashMap<(Icon, u32), IconMask>,
}

impl IconCache {
    pub fn get(&mut self, icon: Icon, size: u32) -> &IconMask {
        self.map.entry((icon, size)).or_insert_with(|| {
            let svg = icon.svg();
            let two_tone = svg.contains(SECONDARY_INK);
            let primary_src = if two_tone { svg.replace(SECONDARY_INK, "none") } else { svg.to_string() };
            let primary = rasterize(&primary_src, size).unwrap_or_else(|| vec![0; (size * size) as usize]);
            let secondary = two_tone.then(|| {
                rasterize(&svg.replace(PRIMARY_INK, "none"), size).unwrap_or_else(|| vec![0; (size * size) as usize])
            });
            IconMask { size, primary, secondary }
        })
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_rasterizes_with_ink() {
        let mut cache = IconCache::default();
        for icon in Icon::ALL {
            let m = cache.get(icon, 16);
            let ink: u32 = m.primary.iter().map(|&a| u32::from(a)).sum();
            assert!(ink > 255 * 4, "{icon:?} salió vacío");
        }
    }

    #[test]
    fn wifi_medium_is_two_tone() {
        let mut cache = IconCache::default();
        let m = cache.get(Icon::WifiMedium, 16);
        let dim: u32 = m.secondary.as_ref().expect("dos tonos").iter().map(|&a| u32::from(a)).sum();
        assert!(dim > 0);
        assert!(cache.get(Icon::Check, 16).secondary.is_none());
    }
}
