//! Clientes D-Bus nativos en Rust puro para Reliquia OS (`reliquia-dbus`).
//!
//! Implementación sobre `zbus` planificada en Fase 1:
//! - `NetworkManager` + `iwd`
//! - `BlueZ`
//! - `elogind`
//! - `Polkit`
//! - `StatusNotifierItem` (SNI)

/// Nombres de bus estándar usados por los servicios del sistema.
pub mod services {
    pub const NETWORK_MANAGER: &str = "org.freedesktop.NetworkManager";
    pub const LOGIN1: &str = "org.freedesktop.login1";
    pub const BLUEZ: &str = "org.bluez";
    pub const POLKIT: &str = "org.freedesktop.PolicyKit1";
    pub const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
    pub const STATUS_NOTIFIER_WATCHER: &str = "org.kde.StatusNotifierWatcher";
}
