//! Íconos SVG del diseño (trazo de 1,5 px sobre grilla de 16), rasterizados con `resvg`.
//!
//! Cada ícono se rasteriza **una vez por tamaño físico** a una máscara de cobertura
//! (1 byte por píxel) y se tiñe al pintar, así el mismo bitmap sirve para tinta,
//! cobre o texto secundario y para los dos temas. Los íconos de dos tonos (Wi‑Fi
//! con barras apagadas) guardan una segunda máscara para la parte tenue.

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

fn rasterize(svg: &str, size: u32) -> Option<Vec<u8>> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt, &resvg::usvg::Resolvers::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let s = size as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pixmap.as_mut());
    Some(pixmap.data().chunks_exact(4).map(|px| px[3]).collect())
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
