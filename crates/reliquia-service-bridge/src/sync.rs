//! Sincronización idempotente entre unidades systemd instaladas por APT y `/etc/sv/` de `runit`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use crate::parser::ServiceUnit;
use crate::translator::{MANAGED_MARKER, TranslationOutcome, translate_unit};

/// Prefijos de unidades internas del sistema que NO deben traducirse a servicios runit genéricos.
const IGNORED_PREFIXES: &[&str] = &[
    "systemd-",
    "user@",
    "user-runtime-dir@",
    "getty",
    "serial-getty",
    "console-getty",
    "container-getty",
    "autovt",
    "dbus",
    "elogind",
    "polkit",
    "udev",
    "kmod",
    "runit",
    "NetworkManager",
    "nm-priv-helper",
    "alsa-",
    "iwd",
    "wpa_supplicant",
    "apt-daily",
    "dpkg-db-backup",
    "e2scrub",
    "fstrim",
    "logrotate",
    "man-db",
    "pam_namespace",
    "rescue",
    "emergency",
    "rc-local",
    "initrd-",
    "modprobe@",
    "quotaon",
    "hwclock",
    "ifup",
    "networking",
    "debug-shell",
    "system-update",
    "cryptdisks",
    "lvm2-",
    "dm-event",
];

#[derive(Debug, Clone)]
pub struct SyncConfig {
    /// Directorios de unidades systemd ordenados de mayor a menor prioridad.
    pub unit_dirs: Vec<PathBuf>,
    /// Directorio de definiciones de servicios runit (por defecto `/etc/sv`).
    pub sv_dir: PathBuf,
    /// Directorio de plantillas nativas de `runit-services` en Debian (por defecto `/usr/share/runit/sv`).
    pub runit_services_dir: PathBuf,
    /// Directorio de servicios habilitados de runit (por defecto `/etc/runit/runsvdir/default`).
    pub runsvdir: PathBuf,
    /// Si `true`, crea symlink en `runsvdir` para los servicios nuevos traducidos que tienen `WantedBy=multi-user.target` o `graphical.target`.
    pub enable_translated: bool,
    /// Si `true`, no escribe cambios en disco.
    pub dry_run: bool,
    /// Si `true`, omite salida en consola cuando no hubo cambios ni avisos.
    pub quiet_unchanged: bool,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            unit_dirs: vec![
                PathBuf::from("/etc/systemd/system"),
                PathBuf::from("/usr/lib/systemd/system"),
                PathBuf::from("/lib/systemd/system"),
            ],
            sv_dir: PathBuf::from("/etc/sv"),
            runit_services_dir: PathBuf::from("/usr/share/runit/sv"),
            runsvdir: PathBuf::from("/etc/runit/runsvdir/default"),
            enable_translated: true,
            dry_run: false,
            quiet_unchanged: false,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct ManualReviewItem {
    pub service: String,
    pub source_unit: PathBuf,
    pub reasons: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct SyncReport {
    pub created: Vec<String>,
    pub updated: Vec<String>,
    pub enabled: Vec<String>,
    pub removed: Vec<String>,
    pub unchanged: Vec<String>,
    pub skipped_native: Vec<String>,
    pub manual_review: Vec<ManualReviewItem>,
    pub errors: Vec<String>,
}

impl SyncReport {
    pub fn has_changes_or_notices(&self) -> bool {
        !self.created.is_empty()
            || !self.updated.is_empty()
            || !self.removed.is_empty()
            || !self.manual_review.is_empty()
            || !self.errors.is_empty()
    }
}

pub fn is_ignored_unit(name: &str) -> bool {
    if name.contains('@') {
        return true;
    }
    IGNORED_PREFIXES
        .iter()
        .any(|prefix| name == *prefix || name.starts_with(prefix))
}

pub fn is_managed_sv_dir(sv_service_dir: &Path) -> bool {
    let run_path = sv_service_dir.join("run");
    fs::read_to_string(run_path)
        .map(|content| content.contains(MANAGED_MARKER))
        .unwrap_or(false)
}

/// Descubre unidades `.service` respetando la precedencia de `unit_dirs` (sin duplicar por usrmerge).
pub fn discover_units(unit_dirs: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    let mut seen_dirs = BTreeSet::new();

    for dir in unit_dirs {
        let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
        if !seen_dirs.insert(canonical) {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(service_name) = file_name.strip_suffix(".service") else {
                continue;
            };
            if is_ignored_unit(service_name) {
                continue;
            }
            // Ignorar symlinks que apunten a /dev/null (unidades enmascaradas) o aliases a otro .service
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.file_type().is_symlink() {
                    if let Ok(target) = fs::read_link(&path) {
                        let tstr = target.to_string_lossy();
                        if tstr == "/dev/null" || tstr.ends_with(".service") {
                            continue;
                        }
                    }
                } else if !meta.is_file() {
                    continue;
                }
            }
            found.entry(service_name.to_string()).or_insert(path);
        }
    }

    found
}

pub fn run_sync(cfg: &SyncConfig) -> io::Result<SyncReport> {
    let mut report = SyncReport::default();
    let units = discover_units(&cfg.unit_dirs);

    if !cfg.dry_run {
        fs::create_dir_all(&cfg.sv_dir)?;
    }

    for (service_name, unit_path) in &units {
        let target_sv = cfg.sv_dir.join(service_name);

        if (target_sv.exists() && !is_managed_sv_dir(&target_sv))
            || cfg.runit_services_dir.join(service_name).is_dir()
        {
            report.skipped_native.push(service_name.clone());
            continue;
        }

        let unit = match ServiceUnit::from_file(unit_path) {
            Ok(u) => u,
            Err(err) => {
                report
                    .errors
                    .push(format!("{service_name}: error leyendo {}: {err}", unit_path.display()));
                continue;
            }
        };

        // Si un alias ya existe como servicio nativo de runit o runit-services, respetarlo.
        if has_native_alias(&cfg.sv_dir, &cfg.runit_services_dir, &unit.alias) {
            report.skipped_native.push(service_name.clone());
            continue;
        }

        // Solo traducir servicios pensados para habilitarse en arranque normal o con ExecStart válido.
        match translate_unit(&unit) {
            TranslationOutcome::NeedsManualReview { reasons } => {
                report.manual_review.push(ManualReviewItem {
                    service: service_name.clone(),
                    source_unit: unit_path.clone(),
                    reasons,
                });
            }
            TranslationOutcome::Translated {
                run_script,
                finish_script,
                ..
            } => {
                let run_path = target_sv.join("run");
                let finish_path = target_sv.join("finish");

                let existing_run = fs::read_to_string(&run_path).ok();
                let existing_finish = fs::read_to_string(&finish_path).ok();

                let changed = existing_run.as_deref() != Some(run_script.as_str())
                    || existing_finish.as_deref() != finish_script.as_deref();

                if !changed {
                    report.unchanged.push(service_name.clone());
                } else {
                    let is_new = !target_sv.exists();
                    if !cfg.dry_run {
                        write_sv_files(&target_sv, &run_script, finish_script.as_deref())?;
                    }
                    if is_new {
                        report.created.push(service_name.clone());
                    } else {
                        report.updated.push(service_name.clone());
                    }
                }

                if cfg.enable_translated && should_auto_enable(&unit) {
                    let link_path = cfg.runsvdir.join(service_name);
                    if !link_path.exists() {
                        if !cfg.dry_run {
                            fs::create_dir_all(&cfg.runsvdir)?;
                            symlink(&target_sv, &link_path)?;
                        }
                        report.enabled.push(service_name.clone());
                    }
                }
            }
        }
    }

    // Limpiar servicios gestionados por el bridge cuyo `.service` fue desinstalado
    if let Ok(entries) = fs::read_dir(&cfg.sv_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() || !is_managed_sv_dir(&path) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !units.contains_key(name) {
                if !cfg.dry_run {
                    let link_path = cfg.runsvdir.join(name);
                    if link_path.symlink_metadata().is_ok() {
                        let _ = fs::remove_file(&link_path);
                    }
                    let _ = fs::remove_dir_all(&path);
                }
                report.removed.push(name.to_string());
            }
        }
    }

    Ok(report)
}

fn has_native_alias(sv_dir: &Path, runit_services_dir: &Path, aliases: &[String]) -> bool {
    for alias in aliases {
        let base = alias.strip_suffix(".service").unwrap_or(alias);
        let candidate = sv_dir.join(base);
        if candidate.exists() && !is_managed_sv_dir(&candidate) {
            return true;
        }
        if runit_services_dir.join(base).is_dir() {
            return true;
        }
    }
    false
}

fn should_auto_enable(unit: &ServiceUnit) -> bool {
    unit.wanted_by.iter().any(|target| {
        matches!(
            target.as_str(),
            "multi-user.target" | "graphical.target" | "default.target" | "network-online.target"
        )
    })
}

pub fn write_sv_files(
    target_sv: &Path,
    run_script: &str,
    finish_script: Option<&str>,
) -> io::Result<()> {
    fs::create_dir_all(target_sv)?;

    let run_path = target_sv.join("run");
    fs::write(&run_path, run_script)?;
    fs::set_permissions(&run_path, fs::Permissions::from_mode(0o755))?;

    let finish_path = target_sv.join("finish");
    match finish_script {
        Some(content) => {
            fs::write(&finish_path, content)?;
            fs::set_permissions(&finish_path, fs::Permissions::from_mode(0o755))?;
        }
        None => {
            if finish_path.exists() {
                let _ = fs::remove_file(&finish_path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("reliquia-bridge-test-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sync_translates_respects_native_and_cleans_removed() {
        let root = make_temp_dir("sync");
        let unit_dir = root.join("units");
        let sv_dir = root.join("sv");
        let runsvdir = root.join("runsvdir");
        fs::create_dir_all(&unit_dir).unwrap();
        fs::create_dir_all(sv_dir.join("native-svc")).unwrap();
        fs::write(sv_dir.join("native-svc/run"), "#!/bin/sh\nexec /bin/native\n").unwrap();

        // Unidad traducible (estilo cron/cups/ssh)
        fs::write(
            unit_dir.join("demo-api.service"),
            "[Unit]\nDescription=Demo API\n[Service]\nType=simple\nExecStart=/usr/bin/demo-api\n[Install]\nWantedBy=multi-user.target\n",
        )
        .unwrap();

        // Unidad con servicio nativo ya existente -> no debe tocarse
        fs::write(
            unit_dir.join("native-svc.service"),
            "[Service]\nType=simple\nExecStart=/usr/bin/other\n",
        )
        .unwrap();

        // Unidad compleja (forking) -> debe reportar revisión manual
        fs::write(
            unit_dir.join("legacy-fork.service"),
            "[Service]\nType=forking\nExecStart=/usr/sbin/legacy\n",
        )
        .unwrap();

        let cfg = SyncConfig {
            unit_dirs: vec![unit_dir.clone()],
            sv_dir: sv_dir.clone(),
            runit_services_dir: root.join("runit-services"),
            runsvdir: runsvdir.clone(),
            enable_translated: true,
            dry_run: false,
            quiet_unchanged: false,
        };

        let r1 = run_sync(&cfg).unwrap();
        assert_eq!(r1.created, vec!["demo-api"]);
        assert_eq!(r1.enabled, vec!["demo-api"]);
        assert_eq!(r1.skipped_native, vec!["native-svc"]);
        assert_eq!(r1.manual_review.len(), 1);
        assert_eq!(r1.manual_review[0].service, "legacy-fork");
        assert!(sv_dir.join("demo-api/run").is_file());
        assert!(runsvdir.join("demo-api").is_symlink());
        // Verifica que native-svc no fue sobrescrito
        assert!(
            fs::read_to_string(sv_dir.join("native-svc/run"))
                .unwrap()
                .contains("/bin/native")
        );

        // Segunda pasada: idempotente
        let r2 = run_sync(&cfg).unwrap();
        assert!(r2.created.is_empty());
        assert!(r2.updated.is_empty());
        assert_eq!(r2.unchanged, vec!["demo-api"]);

        // Desinstalar demo-api.service -> se limpia automáticamente
        fs::remove_file(unit_dir.join("demo-api.service")).unwrap();
        let r3 = run_sync(&cfg).unwrap();
        assert_eq!(r3.removed, vec!["demo-api"]);
        assert!(!sv_dir.join("demo-api").exists());
        assert!(runsvdir.join("demo-api").symlink_metadata().is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
