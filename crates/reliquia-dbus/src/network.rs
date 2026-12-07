//! Cliente `zbus` (blocking, sin tokio) para `NetworkManager` + `iwd`.

use std::collections::HashMap;
use std::fmt;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, Value};

use crate::error::Result;
use crate::{name_has_owner, services};

const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_IFACE: &str = "org.freedesktop.NetworkManager";
const NM_DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIFI_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmState {
    Unknown,
    Asleep,
    Disconnected,
    Disconnecting,
    Connecting,
    ConnectedLocal,
    ConnectedSite,
    ConnectedGlobal,
}

impl NmState {
    pub fn from_u32(v: u32) -> Self {
        match v {
            10 => Self::Asleep,
            20 => Self::Disconnected,
            30 => Self::Disconnecting,
            40 => Self::Connecting,
            50 => Self::ConnectedLocal,
            60 => Self::ConnectedSite,
            70 => Self::ConnectedGlobal,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Asleep => "asleep",
            Self::Disconnected => "disconnected",
            Self::Disconnecting => "disconnecting",
            Self::Connecting => "connecting",
            Self::ConnectedLocal => "connected-local",
            Self::ConnectedSite => "connected-site",
            Self::ConnectedGlobal => "connected-global",
        }
    }
}

impl fmt::Display for NmState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmConnectivity {
    Unknown,
    None,
    Portal,
    Limited,
    Full,
}

impl NmConnectivity {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::None,
            2 => Self::Portal,
            3 => Self::Limited,
            4 => Self::Full,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::None => "none",
            Self::Portal => "portal",
            Self::Limited => "limited",
            Self::Full => "full",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceType {
    Ethernet,
    Wifi,
    Bluetooth,
    Bridge,
    Tun,
    WireGuard,
    Loopback,
    Generic,
    Other(u32),
}

impl DeviceType {
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Ethernet,
            2 => Self::Wifi,
            5 => Self::Bluetooth,
            13 => Self::Bridge,
            14 => Self::Generic,
            16 => Self::Tun,
            29 => Self::WireGuard,
            32 => Self::Loopback,
            other => Self::Other(other),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ethernet => "ethernet",
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
            Self::Bridge => "bridge",
            Self::Tun => "tun",
            Self::WireGuard => "wireguard",
            Self::Loopback => "loopback",
            Self::Generic => "generic",
            Self::Other(_) => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Open,
    Wep,
    Wpa,
    Wpa2,
    Wpa3,
}

impl WifiSecurity {
    pub fn from_nm_flags(flags: u32, wpa_flags: u32, rsn_flags: u32) -> Self {
        // NM80211ApSecurityFlags: KEY_MGMT_SAE = 0x400 (WPA3)
        if rsn_flags & 0x400 != 0 {
            Self::Wpa3
        } else if rsn_flags != 0 {
            Self::Wpa2
        } else if wpa_flags != 0 {
            Self::Wpa
        } else if flags & 0x1 != 0 {
            Self::Wep
        } else {
            Self::Open
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Wep => "wep",
            Self::Wpa => "wpa",
            Self::Wpa2 => "wpa2",
            Self::Wpa3 => "wpa3",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetworkDevice {
    pub object_path: String,
    pub interface: String,
    pub device_type: DeviceType,
    pub state: u32,
    pub driver: String,
    pub managed: bool,
}

#[derive(Debug, Clone)]
pub struct WifiAccessPoint {
    pub object_path: String,
    pub ssid: String,
    pub strength: u8,
    pub frequency_mhz: u32,
    pub security: WifiSecurity,
}

#[derive(Debug, Clone)]
pub struct NetworkSummary {
    pub version: String,
    pub state: NmState,
    pub connectivity: NmConnectivity,
    pub wireless_enabled: bool,
    pub iwd_active: bool,
    pub device_count: usize,
}

pub struct NetworkManagerClient<'a> {
    conn: &'a Connection,
}

impl<'a> NetworkManagerClient<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn is_available(&self) -> bool {
        name_has_owner(self.conn, services::NETWORK_MANAGER)
    }

    pub fn iwd_active(&self) -> bool {
        name_has_owner(self.conn, services::IWD)
    }

    fn root_proxy(&self) -> Result<Proxy<'a>> {
        Ok(Proxy::new(self.conn, services::NETWORK_MANAGER, NM_PATH, NM_IFACE)?)
    }

    pub fn version(&self) -> Result<String> {
        Ok(self.root_proxy()?.get_property("Version")?)
    }

    pub fn state(&self) -> Result<NmState> {
        let raw: u32 = self.root_proxy()?.get_property("State")?;
        Ok(NmState::from_u32(raw))
    }

    pub fn connectivity(&self) -> Result<NmConnectivity> {
        let raw: u32 = self.root_proxy()?.get_property("Connectivity")?;
        Ok(NmConnectivity::from_u32(raw))
    }

    pub fn wireless_enabled(&self) -> Result<bool> {
        Ok(self.root_proxy()?.get_property("WirelessEnabled")?)
    }

    pub fn set_wireless_enabled(&self, enabled: bool) -> Result<()> {
        self.root_proxy()?.set_property("WirelessEnabled", enabled)?;
        Ok(())
    }

    pub fn summary(&self) -> Result<NetworkSummary> {
        let version = self.version()?;
        let state = self.state()?;
        let connectivity = self.connectivity()?;
        let wireless_enabled = self.wireless_enabled().unwrap_or(false);
        let devices = self.devices().unwrap_or_default();
        Ok(NetworkSummary {
            version,
            state,
            connectivity,
            wireless_enabled,
            iwd_active: self.iwd_active(),
            device_count: devices.len(),
        })
    }

    pub fn devices(&self) -> Result<Vec<NetworkDevice>> {
        let paths: Vec<OwnedObjectPath> = self.root_proxy()?.call("GetDevices", &())?;
        let mut out = Vec::with_capacity(paths.len());
        for path in paths {
            let p = Proxy::new(
                self.conn,
                services::NETWORK_MANAGER,
                path.as_str(),
                NM_DEVICE_IFACE,
            )?;
            let interface: String = p.get_property("Interface").unwrap_or_default();
            let raw_type: u32 = p.get_property("DeviceType").unwrap_or(0);
            let state: u32 = p.get_property("State").unwrap_or(0);
            let driver: String = p.get_property("Driver").unwrap_or_default();
            let managed: bool = p.get_property("Managed").unwrap_or(false);
            out.push(NetworkDevice {
                object_path: path.to_string(),
                interface,
                device_type: DeviceType::from_u32(raw_type),
                state,
                driver,
                managed,
            });
        }
        Ok(out)
    }

    pub fn request_wifi_scan(&self, device_path: &str) -> Result<()> {
        let p = Proxy::new(
            self.conn,
            services::NETWORK_MANAGER,
            device_path,
            NM_WIFI_IFACE,
        )?;
        let opts: HashMap<&str, Value<'_>> = HashMap::new();
        let _: () = p.call("RequestScan", &(opts,))?;
        Ok(())
    }

    pub fn wifi_access_points(&self, device_path: &str) -> Result<Vec<WifiAccessPoint>> {
        let p = Proxy::new(
            self.conn,
            services::NETWORK_MANAGER,
            device_path,
            NM_WIFI_IFACE,
        )?;
        let ap_paths: Vec<OwnedObjectPath> = p.call("GetAllAccessPoints", &())?;
        let mut aps = Vec::with_capacity(ap_paths.len());
        for ap_path in ap_paths {
            let ap = Proxy::new(
                self.conn,
                services::NETWORK_MANAGER,
                ap_path.as_str(),
                NM_AP_IFACE,
            )?;
            let raw_ssid: Vec<u8> = ap.get_property("Ssid").unwrap_or_default();
            if raw_ssid.is_empty() {
                continue;
            }
            let ssid = String::from_utf8_lossy(&raw_ssid).into_owned();
            let strength: u8 = ap.get_property("Strength").unwrap_or(0);
            let frequency_mhz: u32 = ap.get_property("Frequency").unwrap_or(0);
            let flags: u32 = ap.get_property("Flags").unwrap_or(0);
            let wpa_flags: u32 = ap.get_property("WpaFlags").unwrap_or(0);
            let rsn_flags: u32 = ap.get_property("RsnFlags").unwrap_or(0);
            aps.push(WifiAccessPoint {
                object_path: ap_path.to_string(),
                ssid,
                strength,
                frequency_mhz,
                security: WifiSecurity::from_nm_flags(flags, wpa_flags, rsn_flags),
            });
        }
        aps.sort_by(|a, b| b.strength.cmp(&a.strength).then_with(|| a.ssid.cmp(&b.ssid)));
        Ok(aps)
    }

    pub fn connect_wifi(
        &self,
        device_path: &str,
        ap_path: &str,
        ssid: &str,
        password: Option<&str>,
    ) -> Result<String> {
        let mut conn_section: HashMap<&str, Value<'_>> = HashMap::new();
        conn_section.insert("type", Value::from("802-11-wireless"));
        conn_section.insert("id", Value::from(ssid));

        let mut wifi_section: HashMap<&str, Value<'_>> = HashMap::new();
        wifi_section.insert("ssid", Value::from(ssid.as_bytes().to_vec()));
        wifi_section.insert("mode", Value::from("infrastructure"));

        let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
        settings.insert("connection", conn_section);
        settings.insert("802-11-wireless", wifi_section);

        if let Some(psk) = password
            && !psk.is_empty()
        {
            let mut sec: HashMap<&str, Value<'_>> = HashMap::new();
            sec.insert("key-mgmt", Value::from("wpa-psk"));
            sec.insert("psk", Value::from(psk));
            settings.insert("802-11-wireless-security", sec);
        }

        let dev_obj = OwnedObjectPath::try_from(device_path)?;
        let ap_obj = OwnedObjectPath::try_from(ap_path)?;
        let (_conn_path, active_path): (OwnedObjectPath, OwnedObjectPath) =
            self.root_proxy()?
                .call("AddAndActivateConnection", &(settings, dev_obj, ap_obj))?;
        Ok(active_path.to_string())
    }

    pub fn disconnect_device(&self, device_path: &str) -> Result<()> {
        let p = Proxy::new(
            self.conn,
            services::NETWORK_MANAGER,
            device_path,
            NM_DEVICE_IFACE,
        )?;
        let _: () = p.call("Disconnect", &())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_nm_states_and_wifi_security() {
        assert_eq!(NmState::from_u32(70), NmState::ConnectedGlobal);
        assert_eq!(NmState::from_u32(20), NmState::Disconnected);
        assert_eq!(NmConnectivity::from_u32(4), NmConnectivity::Full);
        assert_eq!(WifiSecurity::from_nm_flags(0, 0, 0), WifiSecurity::Open);
        assert_eq!(WifiSecurity::from_nm_flags(1, 0, 0), WifiSecurity::Wep);
        assert_eq!(WifiSecurity::from_nm_flags(1, 0x100, 0), WifiSecurity::Wpa);
        assert_eq!(WifiSecurity::from_nm_flags(1, 0, 0x100), WifiSecurity::Wpa2);
        assert_eq!(WifiSecurity::from_nm_flags(1, 0, 0x400), WifiSecurity::Wpa3);
    }
}
