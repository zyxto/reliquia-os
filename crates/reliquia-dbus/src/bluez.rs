//! Cliente `zbus` base para `BlueZ` (`org.bluez`).

use std::collections::HashMap;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::error::Result;
use crate::{name_has_owner, services};

type ManagedObjects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

#[derive(Debug, Clone)]
pub struct BluetoothAdapter {
    pub object_path: String,
    pub alias: String,
    pub address: String,
    pub powered: bool,
}

pub struct BluezClient<'a> {
    conn: &'a Connection,
}

impl<'a> BluezClient<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn is_available(&self) -> bool {
        name_has_owner(self.conn, services::BLUEZ)
    }

    pub fn adapters(&self) -> Result<Vec<BluetoothAdapter>> {
        let p = Proxy::new(
            self.conn,
            services::BLUEZ,
            "/",
            "org.freedesktop.DBus.ObjectManager",
        )?;
        let objects: ManagedObjects = p.call("GetManagedObjects", &())?;
        let mut out = Vec::new();
        for (path, ifaces) in objects {
            if let Some(props) = ifaces.get("org.bluez.Adapter1") {
                let alias = props
                    .get("Alias")
                    .and_then(|v| v.downcast_ref::<String>().ok())
                    .unwrap_or_default();
                let address = props
                    .get("Address")
                    .and_then(|v| v.downcast_ref::<String>().ok())
                    .unwrap_or_default();
                let powered = props
                    .get("Powered")
                    .and_then(|v| v.downcast_ref::<bool>().ok())
                    .unwrap_or(false);
                out.push(BluetoothAdapter {
                    object_path: path.to_string(),
                    alias,
                    address,
                    powered,
                });
            }
        }
        Ok(out)
    }
}
