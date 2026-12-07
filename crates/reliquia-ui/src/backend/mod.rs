//! Backend de ventana: X11 con `x11rb` (puro Rust) y MIT-SHM.

pub mod keyboard;
pub mod x11;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Connect(x11rb::errors::ConnectError),
    Connection(x11rb::errors::ConnectionError),
    Reply(x11rb::errors::ReplyError),
    ReplyOrId(x11rb::errors::ReplyOrIdError),
    Io(std::io::Error),
    /// El servidor no ofrece un visual TrueColor de 24 bits BGRX.
    UnsupportedVisual(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Connect(e) => write!(f, "no se pudo conectar al servidor X (¿DISPLAY?): {e}"),
            Error::Connection(e) => write!(f, "conexión X11: {e}"),
            Error::Reply(e) => write!(f, "respuesta X11: {e}"),
            Error::ReplyOrId(e) => write!(f, "X11: {e}"),
            Error::Io(e) => write!(f, "E/S: {e}"),
            Error::UnsupportedVisual(v) => write!(f, "visual no soportado: {v}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<x11rb::errors::ConnectError> for Error {
    fn from(e: x11rb::errors::ConnectError) -> Self {
        Error::Connect(e)
    }
}
impl From<x11rb::errors::ConnectionError> for Error {
    fn from(e: x11rb::errors::ConnectionError) -> Self {
        Error::Connection(e)
    }
}
impl From<x11rb::errors::ReplyError> for Error {
    fn from(e: x11rb::errors::ReplyError) -> Self {
        Error::Reply(e)
    }
}
impl From<x11rb::errors::ReplyOrIdError> for Error {
    fn from(e: x11rb::errors::ReplyOrIdError) -> Self {
        Error::ReplyOrId(e)
    }
}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
