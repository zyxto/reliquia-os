//! Núcleo compartido de Reliquia OS (`reliquia-core`).
//!
//! Provee utilidades de cero dependencias para:
//! - Lectura directa de memoria desde `/proc/meminfo`.
//! - Lectura directa de hardware desde `/sys` (batería, brillo).
//! - Detección de PID 1 y versión de kernel.
//! - Definición unificada de paletas de color Claro/Oscuro.

pub mod meminfo;
pub mod sysfs;
pub mod system;
pub mod theme;
