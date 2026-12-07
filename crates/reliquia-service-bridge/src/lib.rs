//! Puente automático `.service` -> `runit` (`reliquia-service-bridge`).
//!
//! Invocado por APT desde `DPkg::Post-Invoke` o manualmente desde terminal:
//! - `reliquia-service-bridge sync`
//! - `reliquia-service-bridge translate <unidad.service> [--output <dir>] [--dry-run]`
//! - `reliquia-service-bridge status`

pub mod parser;
pub mod sync;
pub mod translator;

use std::fs;
use std::path::{Path, PathBuf};

use parser::ServiceUnit;
use sync::{SyncConfig, is_managed_sv_dir, run_sync, write_sv_files};
use translator::{TranslationOutcome, translate_unit};

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return 0;
    }

    let (subcmd, rest) = match args.first().map(String::as_str) {
        None => ("sync", &args[..]),
        Some(s) if s.starts_with('-') => ("sync", args),
        Some(s) => (s, &args[1..]),
    };

    match subcmd {
        "sync" => cmd_sync(rest),
        "translate" => cmd_translate(rest),
        "status" => cmd_status(rest),
        other => {
            eprintln!("reliquia-service-bridge: subcomando desconocido '{other}'");
            eprintln!("Usá 'reliquia-service-bridge --help' para ver las opciones.");
            2
        }
    }
}

fn cmd_sync(args: &[String]) -> i32 {
    let mut cfg = SyncConfig::default();
    let mut custom_unit_dirs = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sv-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    cfg.sv_dir = PathBuf::from(v);
                }
            }
            "--runsvdir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    cfg.runsvdir = PathBuf::from(v);
                }
            }
            "--unit-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    custom_unit_dirs.push(PathBuf::from(v));
                }
            }
            "--no-enable" => cfg.enable_translated = false,
            "--enable" => cfg.enable_translated = true,
            "--dry-run" => cfg.dry_run = true,
            "--quiet-unchanged" => cfg.quiet_unchanged = true,
            unknown => {
                eprintln!("reliquia-service-bridge sync: opción desconocida '{unknown}'");
                return 2;
            }
        }
        i += 1;
    }

    if !custom_unit_dirs.is_empty() {
        cfg.unit_dirs = custom_unit_dirs;
    }

    match run_sync(&cfg) {
        Ok(report) => {
            if cfg.quiet_unchanged && !report.has_changes_or_notices() {
                return 0;
            }

            let tag = if cfg.dry_run {
                "[reliquia-service-bridge dry-run]"
            } else {
                "[reliquia-service-bridge]"
            };

            if !report.created.is_empty() {
                println!("{tag} Servicios traducidos a runit: {}", report.created.join(", "));
            }
            if !report.updated.is_empty() {
                println!("{tag} Servicios actualizados: {}", report.updated.join(", "));
            }
            if !report.enabled.is_empty() {
                println!("{tag} Servicios habilitados en runsvdir: {}", report.enabled.join(", "));
            }
            if !report.removed.is_empty() {
                println!("{tag} Servicios removidos (paquete desinstalado): {}", report.removed.join(", "));
            }
            if !cfg.quiet_unchanged {
                println!(
                    "{tag} Resumen: creados={}, actualizados={}, sin_cambios={}, nativos_respetados={}, revision_manual={}",
                    report.created.len(),
                    report.updated.len(),
                    report.unchanged.len(),
                    report.skipped_native.len(),
                    report.manual_review.len(),
                );
            }

            for item in &report.manual_review {
                eprintln!(
                    "{tag} AVISO: '{}' ({}) requiere revisión manual:",
                    item.service,
                    item.source_unit.display()
                );
                for reason in &item.reasons {
                    eprintln!("  - {reason}");
                }
            }

            for err in &report.errors {
                eprintln!("{tag} ERROR: {err}");
            }

            if report.errors.is_empty() { 0 } else { 1 }
        }
        Err(err) => {
            eprintln!("[reliquia-service-bridge] ERROR al sincronizar: {err}");
            1
        }
    }
}

fn cmd_translate(args: &[String]) -> i32 {
    let mut unit_path: Option<PathBuf> = None;
    let mut output_dir: Option<PathBuf> = None;
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--output" | "-o" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    output_dir = Some(PathBuf::from(v));
                }
            }
            "--dry-run" => dry_run = true,
            other if !other.starts_with('-') && unit_path.is_none() => {
                unit_path = Some(PathBuf::from(other));
            }
            unknown => {
                eprintln!("reliquia-service-bridge translate: argumento inesperado '{unknown}'");
                return 2;
            }
        }
        i += 1;
    }

    let Some(path) = unit_path else {
        eprintln!("Uso: reliquia-service-bridge translate <unidad.service> [--output <dir>] [--dry-run]");
        return 2;
    };

    let unit = match ServiceUnit::from_file(&path) {
        Ok(u) => u,
        Err(err) => {
            eprintln!("reliquia-service-bridge: no se pudo leer '{}': {err}", path.display());
            return 1;
        }
    };

    match translate_unit(&unit) {
        TranslationOutcome::Translated {
            run_script,
            finish_script,
            warnings,
        } => {
            for w in &warnings {
                eprintln!("[reliquia-service-bridge] Nota: {w}");
            }
            if let Some(dir) = output_dir {
                let target = dir.join(&unit.name);
                if dry_run {
                    println!("# Destino (dry-run): {}/run", target.display());
                    print!("{run_script}");
                } else if let Err(err) = write_sv_files(&target, &run_script, finish_script.as_deref()) {
                    eprintln!("reliquia-service-bridge: error escribiendo '{}': {err}", target.display());
                    return 1;
                } else {
                    println!(
                        "[reliquia-service-bridge] Generado servicio runit en {}",
                        target.display()
                    );
                }
            } else {
                print!("{run_script}");
                if let Some(finish) = finish_script {
                    println!("\n# --- finish ---\n{finish}");
                }
            }
            0
        }
        TranslationOutcome::NeedsManualReview { reasons } => {
            eprintln!(
                "[reliquia-service-bridge] '{}' requiere revisión manual:",
                unit.name
            );
            for r in reasons {
                eprintln!("  - {r}");
            }
            3
        }
    }
}

fn cmd_status(args: &[String]) -> i32 {
    let mut sv_dir = PathBuf::from("/etc/sv");
    let mut runsvdir = PathBuf::from("/etc/runit/runsvdir/default");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sv-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    sv_dir = PathBuf::from(v);
                }
            }
            "--runsvdir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    runsvdir = PathBuf::from(v);
                }
            }
            unknown => {
                eprintln!("reliquia-service-bridge status: opción desconocida '{unknown}'");
                return 2;
            }
        }
        i += 1;
    }

    let mut managed = Vec::new();
    let mut native = Vec::new();

    if let Ok(entries) = fs::read_dir(&sv_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let enabled = is_enabled(&runsvdir, name);
            let label = if enabled {
                format!("{name} (habilitado)")
            } else {
                format!("{name} (inactivo)")
            };
            if is_managed_sv_dir(&path) {
                managed.push(label);
            } else {
                native.push(label);
            }
        }
    }

    managed.sort();
    native.sort();

    println!("sv_dir={}", sv_dir.display());
    println!("managed_count={}", managed.len());
    for m in &managed {
        println!("managed={m}");
    }
    println!("native_count={}", native.len());
    for n in &native {
        println!("native={n}");
    }
    0
}

fn is_enabled(runsvdir: &Path, name: &str) -> bool {
    runsvdir.join(name).symlink_metadata().is_ok()
}

fn print_help() {
    println!("reliquia-service-bridge — Traductor automático de unidades systemd (.service) a runit");
    println!();
    println!("Uso:");
    println!("  reliquia-service-bridge sync [--unit-dir DIR] [--sv-dir DIR] [--runsvdir DIR] [--no-enable] [--dry-run] [--quiet-unchanged]");
    println!("  reliquia-service-bridge translate <unidad.service> [--output DIR] [--dry-run]");
    println!("  reliquia-service-bridge status [--sv-dir DIR] [--runsvdir DIR]");
}
