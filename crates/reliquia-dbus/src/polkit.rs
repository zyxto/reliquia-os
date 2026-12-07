//! Cliente `zbus` para `polkitd` (`org.freedesktop.PolicyKit1`).

use zbus::blocking::{Connection, Proxy};

use crate::error::Result;
use crate::{name_has_owner, services};

const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const POLKIT_IFACE: &str = "org.freedesktop.PolicyKit1.Authority";

#[derive(Debug, Clone)]
pub struct PolkitInfo {
    pub backend_name: String,
    pub backend_version: String,
}

pub struct PolkitClient<'a> {
    conn: &'a Connection,
}

impl<'a> PolkitClient<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn is_available(&self) -> bool {
        name_has_owner(self.conn, services::POLKIT)
    }

    pub fn authority_info(&self) -> Result<PolkitInfo> {
        let p = Proxy::new(self.conn, services::POLKIT, POLKIT_PATH, POLKIT_IFACE)?;
        let backend_name: String = p.get_property("BackendName")?;
        let backend_version: String = p.get_property("BackendVersion")?;
        Ok(PolkitInfo {
            backend_name,
            backend_version,
        })
    }
}
