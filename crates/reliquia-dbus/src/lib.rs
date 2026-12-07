//! Clientes D-Bus nativos en Rust puro para Reliquia OS (`reliquia-dbus`).
//!
//! Construido sobre `zbus` (blocking API + `async-io`, sin `tokio`) para mínimo consumo de RAM:
//! - `NetworkManager` + `iwd`
//! - `elogind` (`org.freedesktop.login1`)
//! - `Polkit` (`org.freedesktop.PolicyKit1`)
//! - `BlueZ` (`org.bluez`)
//! - Constantes para `StatusNotifierItem` (SNI) y `org.freedesktop.Notifications`

pub mod bluez;
pub mod elogind;
pub mod error;
pub mod network;
pub mod polkit;

use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;
use zbus::names::BusName;

use bluez::BluezClient;
use elogind::{ElogindClient, PowerCapabilities};
use error::Result;
use network::{NetworkManagerClient, NetworkSummary};
use polkit::{PolkitClient, PolkitInfo};

/// Nombres de bus estándar usados por los servicios del sistema.
pub mod services {
    pub const NETWORK_MANAGER: &str = "org.freedesktop.NetworkManager";
    pub const IWD: &str = "net.connman.iwd";
    pub const LOGIN1: &str = "org.freedesktop.login1";
    pub const BLUEZ: &str = "org.bluez";
    pub const POLKIT: &str = "org.freedesktop.PolicyKit1";
    pub const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
    pub const STATUS_NOTIFIER_WATCHER: &str = "org.kde.StatusNotifierWatcher";
}

/// Abre una conexión bloqueante al bus D-Bus del sistema.
pub fn system_connection() -> Result<Connection> {
    Ok(Connection::system()?)
}

/// Abre una conexión bloqueante al bus D-Bus de la sesión actual.
pub fn session_connection() -> Result<Connection> {
    Ok(Connection::session()?)
}

/// Verifica si `bus_name` tiene un dueño activo en el bus D-Bus dado.
pub fn name_has_owner(conn: &Connection, bus_name: &str) -> bool {
    let Ok(proxy) = DBusProxy::new(conn) else {
        return false;
    };
    let Ok(name) = BusName::try_from(bus_name) else {
        return false;
    };
    proxy.name_has_owner(name).unwrap_or(false)
}

#[derive(Debug, Clone)]
pub struct SystemBusProbe {
    pub dbus_system: bool,
    pub elogind_active: bool,
    pub elogind_power: Option<PowerCapabilities>,
    pub polkit_active: bool,
    pub polkit_info: Option<PolkitInfo>,
    pub network_manager_active: bool,
    pub network_summary: Option<NetworkSummary>,
    pub iwd_active: bool,
    pub bluez_active: bool,
}

/// Sondea todos los servicios core del sistema en una sola conexión D-Bus (útil para diagnóstico y QA).
pub fn probe_system_bus() -> Result<SystemBusProbe> {
    let conn = system_connection()?;

    let elogind = ElogindClient::new(&conn);
    let elogind_active = elogind.is_available();
    let elogind_power = elogind.power_capabilities().ok();

    let polkit = PolkitClient::new(&conn);
    // authority_info() puede activar polkitd por D-Bus activation si todavía estaba dormido
    let polkit_info = polkit.authority_info().ok();
    let polkit_active = polkit_info.is_some() || polkit.is_available();

    let nm = NetworkManagerClient::new(&conn);
    let network_summary = nm.summary().ok();
    let network_manager_active = network_summary.is_some() || nm.is_available();
    let iwd_active = nm.iwd_active();

    let bluez = BluezClient::new(&conn);
    let bluez_active = bluez.is_available();

    Ok(SystemBusProbe {
        dbus_system: true,
        elogind_active,
        elogind_power,
        polkit_active,
        polkit_info,
        network_manager_active,
        network_summary,
        iwd_active,
        bluez_active,
    })
}
