//! Lectura directa de `/proc/meminfo` sin invocar subprocesos externos.

use std::fs;
use std::io;

/// Resumen de memoria física y swap en KiB (misma convención que `free(1)` / procps-ng).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemInfo {
    pub mem_total_kib: u64,
    pub mem_free_kib: u64,
    pub mem_available_kib: u64,
    pub buffers_kib: u64,
    pub cached_kib: u64,
    pub s_reclaimable_kib: u64,
    pub shmem_kib: u64,
    pub swap_total_kib: u64,
    pub swap_free_kib: u64,
}

impl MemInfo {
    /// Lee y parsea `/proc/meminfo`.
    pub fn read() -> io::Result<Self> {
        let raw = fs::read_to_string("/proc/meminfo")?;
        Ok(Self::parse(&raw))
    }

    /// Parsea el contenido textual de `/proc/meminfo`.
    pub fn parse(content: &str) -> Self {
        let mut info = Self::default();
        for line in content.lines() {
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let value = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);

            match key {
                "MemTotal" => info.mem_total_kib = value,
                "MemFree" => info.mem_free_kib = value,
                "MemAvailable" => info.mem_available_kib = value,
                "Buffers" => info.buffers_kib = value,
                "Cached" => info.cached_kib = value,
                "SReclaimable" => info.s_reclaimable_kib = value,
                "Shmem" => info.shmem_kib = value,
                "SwapTotal" => info.swap_total_kib = value,
                "SwapFree" => info.swap_free_kib = value,
                _ => {}
            }
        }
        info
    }

    /// Memoria usada según procps-ng 4 (`MemTotal - MemAvailable`, con fallback clásico).
    pub fn used_kib(&self) -> u64 {
        if self.mem_available_kib > 0 && self.mem_total_kib >= self.mem_available_kib {
            self.mem_total_kib - self.mem_available_kib
        } else {
            let buff_cache = self.buffers_kib + self.cached_kib + self.s_reclaimable_kib;
            self.mem_total_kib
                .saturating_sub(self.mem_free_kib)
                .saturating_sub(buff_cache)
        }
    }

    /// Memoria usada redondeada en MiB con un decimal.
    pub fn used_mib(&self) -> f64 {
        self.used_kib() as f64 / 1024.0
    }

    /// Memoria total en MiB.
    pub fn total_mib(&self) -> f64 {
        self.mem_total_kib as f64 / 1024.0
    }

    /// Memoria disponible en MiB.
    pub fn available_mib(&self) -> f64 {
        self.mem_available_kib as f64 / 1024.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_meminfo_and_calculates_used() {
        let sample = "\
MemTotal:         501760 kB
MemFree:          401408 kB
MemAvailable:     450560 kB
Buffers:           10240 kB
Cached:            40960 kB
SReclaimable:       8192 kB
Shmem:              1024 kB
SwapTotal:        250880 kB
SwapFree:         250880 kB
";
        let info = MemInfo::parse(sample);
        assert_eq!(info.mem_total_kib, 501_760);
        assert_eq!(info.mem_available_kib, 450_560);
        assert_eq!(info.used_kib(), 51_200);
        assert!((info.used_mib() - 50.0).abs() < 0.01);
        assert!((info.total_mib() - 490.0).abs() < 0.01);
    }
}
