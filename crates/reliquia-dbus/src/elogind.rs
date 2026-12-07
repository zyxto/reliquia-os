//! Cliente `zbus` para `elogind` (`org.freedesktop.login1`).

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedObjectPath;

use crate::error::Result;
use crate::{name_has_owner, services};

const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER_IFACE: &str = "org.freedesktop.login1.Manager";

#[derive(Debug, Clone)]
pub struct LoginSession {
    pub id: String,
    pub uid: u32,
    pub user: String,
    pub seat: String,
    pub object_path: String,
}

#[derive(Debug, Clone)]
pub struct PowerCapabilities {
    pub can_power_off: String,
    pub can_reboot: String,
    pub can_suspend: String,
}

pub struct ElogindClient<'a> {
    conn: &'a Connection,
}

impl<'a> ElogindClient<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn is_available(&self) -> bool {
        name_has_owner(self.conn, services::LOGIN1)
    }

    fn proxy(&self) -> Result<Proxy<'a>> {
        Ok(Proxy::new(
            self.conn,
            services::LOGIN1,
            LOGIN1_PATH,
            LOGIN1_MANAGER_IFACE,
        )?)
    }

    pub fn power_capabilities(&self) -> Result<PowerCapabilities> {
        let p = self.proxy()?;
        let can_power_off: String = p.call("CanPowerOff", &())?;
        let can_reboot: String = p.call("CanReboot", &())?;
        let can_suspend: String = p.call("CanSuspend", &())?;
        Ok(PowerCapabilities {
            can_power_off,
            can_reboot,
            can_suspend,
        })
    }

    pub fn list_sessions(&self) -> Result<Vec<LoginSession>> {
        let rows: Vec<(String, u32, String, String, OwnedObjectPath)> =
            self.proxy()?.call("ListSessions", &())?;
        Ok(rows
            .into_iter()
            .map(|(id, uid, user, seat, path)| LoginSession {
                id,
                uid,
                user,
                seat,
                object_path: path.to_string(),
            })
            .collect())
    }

    pub fn power_off(&self, interactive: bool) -> Result<()> {
        let _: () = self.proxy()?.call("PowerOff", &(interactive,))?;
        Ok(())
    }

    pub fn reboot(&self, interactive: bool) -> Result<()> {
        let _: () = self.proxy()?.call("Reboot", &(interactive,))?;
        Ok(())
    }

    pub fn suspend(&self, interactive: bool) -> Result<()> {
        let _: () = self.proxy()?.call("Suspend", &(interactive,))?;
        Ok(())
    }
}
