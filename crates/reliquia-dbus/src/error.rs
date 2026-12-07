//! Errores tipados para los clientes D-Bus de Reliquia OS.

use std::fmt;

#[derive(Debug)]
pub enum DbusError {
    Zbus(zbus::Error),
    Variant(zbus::zvariant::Error),
    Fdo(zbus::fdo::Error),
    Message(String),
}

impl fmt::Display for DbusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zbus(e) => write!(f, "D-Bus error: {e}"),
            Self::Variant(e) => write!(f, "D-Bus variant error: {e}"),
            Self::Fdo(e) => write!(f, "D-Bus fdo error: {e}"),
            Self::Message(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for DbusError {}

impl From<zbus::Error> for DbusError {
    fn from(err: zbus::Error) -> Self {
        Self::Zbus(err)
    }
}

impl From<zbus::zvariant::Error> for DbusError {
    fn from(err: zbus::zvariant::Error) -> Self {
        Self::Variant(err)
    }
}

impl From<zbus::fdo::Error> for DbusError {
    fn from(err: zbus::fdo::Error) -> Self {
        Self::Fdo(err)
    }
}

pub type Result<T> = std::result::Result<T, DbusError>;
