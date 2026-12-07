//! Información básica del entorno Linux (kernel, PID 1, hostname).

use std::fs;

/// Instantánea del estado del sistema base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemSnapshot {
    pub kernel_release: String,
    pub pid1_comm: String,
    pub hostname: String,
}

impl SystemSnapshot {
    /// Recolecta kernel, proceso PID 1 y hostname desde `/proc`.
    pub fn collect() -> Self {
        Self {
            kernel_release: read_or_unknown("/proc/sys/kernel/osrelease"),
            pid1_comm: read_or_unknown("/proc/1/comm"),
            hostname: read_or_unknown("/proc/sys/kernel/hostname"),
        }
    }
}

fn read_or_unknown(path: &str) -> String {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}
