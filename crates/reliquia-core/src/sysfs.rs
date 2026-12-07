//! Lectura directa de estado de batería y brillo desde `/sys` (sin `upowerd`).

use std::fs;
use std::path::Path;

/// Información básica de una batería leída de `/sys/class/power_supply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatteryInfo {
    pub name: String,
    pub capacity_percent: u8,
    pub status: String,
}

/// Información básica de retroiluminación leída de `/sys/class/backlight`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklightInfo {
    pub name: String,
    pub brightness: u32,
    pub max_brightness: u32,
}

impl BacklightInfo {
    /// Porcentaje actual de brillo (0..=100).
    pub fn percent(&self) -> u8 {
        if self.max_brightness == 0 {
            return 0;
        }
        ((self.brightness as u64 * 100) / self.max_brightness as u64).min(100) as u8
    }
}

/// Enumera baterías disponibles en `/sys/class/power_supply`.
pub fn read_batteries() -> Vec<BatteryInfo> {
    read_batteries_from(Path::new("/sys/class/power_supply"))
}

pub fn read_batteries_from(base: &Path) -> Vec<BatteryInfo> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let kind = read_trimmed(&path.join("type")).unwrap_or_default();
        if kind != "Battery" {
            continue;
        }
        let Some(capacity) = read_trimmed(&path.join("capacity"))
            .and_then(|s| s.parse::<u8>().ok())
        else {
            continue;
        };
        let status = read_trimmed(&path.join("status")).unwrap_or_else(|| "Unknown".to_string());
        result.push(BatteryInfo {
            name: entry.file_name().to_string_lossy().into_owned(),
            capacity_percent: capacity.min(100),
            status,
        });
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

/// Enumera dispositivos de brillo en `/sys/class/backlight`.
pub fn read_backlights() -> Vec<BacklightInfo> {
    read_backlights_from(Path::new("/sys/class/backlight"))
}

pub fn read_backlights_from(base: &Path) -> Vec<BacklightInfo> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let brightness = read_trimmed(&path.join("brightness"))
            .and_then(|s| s.parse::<u32>().ok());
        let max_brightness = read_trimmed(&path.join("max_brightness"))
            .and_then(|s| s.parse::<u32>().ok());
        if let (Some(brightness), Some(max_brightness)) = (brightness, max_brightness) {
            result.push(BacklightInfo {
                name: entry.file_name().to_string_lossy().into_owned(),
                brightness,
                max_brightness,
            });
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}
