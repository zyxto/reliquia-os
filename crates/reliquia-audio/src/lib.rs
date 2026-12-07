//! Integración PipeWire/WirePlumber para Reliquia OS (`reliquia-audio`).
//!
//! Implementación sobre `pipewire-rs` planificada en Fase 1 y Fase 4:
//! - Enumeración de sinks/sources y cambio de dispositivo por defecto en 1 clic.
//! - Control de volumen por flujo de aplicación.
//! - Seguimiento de hotplug automático (jack 3.5mm, USB DAC, Bluetooth).

/// Tipo de nodo de audio gestionado por PipeWire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioDirection {
    Output,
    Input,
}

/// Representación mínima de un dispositivo de audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: u32,
    pub name: String,
    pub direction: AudioDirection,
    pub is_default: bool,
}
