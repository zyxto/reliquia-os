//! Traductor de `ServiceUnit` (systemd `.service`) a scripts `run` / `finish` de `runit`.

use crate::parser::{ServiceType, ServiceUnit};

pub const MANAGED_MARKER: &str = "# Managed-By: reliquia-service-bridge";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslationOutcome {
    Translated {
        run_script: String,
        finish_script: Option<String>,
        warnings: Vec<String>,
    },
    NeedsManualReview {
        reasons: Vec<String>,
    },
}

/// Traduce una unidad systemd `.service` en scripts POSIX `sh` listos para `runit`.
pub fn translate_unit(unit: &ServiceUnit) -> TranslationOutcome {
    let mut reasons = Vec::new();
    let mut warnings = Vec::new();

    if unit.exec_start.is_empty() {
        reasons.push("La unidad no define ExecStart=".to_string());
    }

    if !unit.unsupported_directives.is_empty() {
        for directive in &unit.unsupported_directives {
            reasons.push(format!(
                "Directiva avanzada sin traducción automática segura: {directive}"
            ));
        }
    }

    match &unit.service_type {
        ServiceType::Simple | ServiceType::Exec | ServiceType::Oneshot => {}
        ServiceType::Notify => {
            warnings.push(
                "Type=notify traducido como proceso en primer plano (runit supervisa el PID directamente)."
                    .to_string(),
            );
        }
        ServiceType::Dbus => {
            warnings.push(
                "Type=dbus traducido como proceso en primer plano (asegurate de que dbus esté activo)."
                    .to_string(),
            );
        }
        ServiceType::Forking => {
            reasons.push(
                "Type=forking hace daemonización en segundo plano; runit requiere ejecución en primer plano (revisar flags como --nodaemon/-f/-D)."
                    .to_string(),
            );
        }
        ServiceType::Unknown(t) => {
            reasons.push(format!("Type={t} no reconocido para traducción automática."));
        }
    }

    if unit.service_type != ServiceType::Oneshot && unit.exec_start.len() > 1 {
        reasons.push(
            "Múltiples directivas ExecStart= solo están soportadas automáticamente en Type=oneshot."
                .to_string(),
        );
    }

    if !reasons.is_empty() {
        return TranslationOutcome::NeedsManualReview { reasons };
    }

    let mut script = String::new();
    script.push_str("#!/bin/sh\n");
    script.push_str(MANAGED_MARKER);
    script.push('\n');
    if let Some(src) = &unit.source_path {
        script.push_str(&format!("# Source-Unit: {}\n", sanitize_comment(src)));
    }
    if let Some(desc) = &unit.description {
        script.push_str(&format!("# Description: {}\n", sanitize_comment(desc)));
    }
    script.push_str("set -eu\n");
    script.push_str("exec 2>&1\n\n");

    // 1. Directorios gestionados (RuntimeDirectory, StateDirectory, CacheDirectory, LogsDirectory)
    let dir_mode = unit.runtime_directory_mode.as_deref().unwrap_or("0755");
    emit_managed_dirs(&mut script, "/run", &unit.runtime_directory, dir_mode, unit);
    emit_managed_dirs(&mut script, "/var/lib", &unit.state_directory, "0755", unit);
    emit_managed_dirs(&mut script, "/var/cache", &unit.cache_directory, "0755", unit);
    emit_managed_dirs(&mut script, "/var/log", &unit.logs_directory, "0755", unit);

    // 2. EnvironmentFile=
    for env_file in &unit.environment_files {
        let qpath = shell_quote(&env_file.path);
        if env_file.optional {
            script.push_str(&format!(
                "if [ -r {qpath} ]; then set -a; . {qpath}; set +a; fi\n"
            ));
        } else {
            script.push_str(&format!(
                "if [ -r {qpath} ]; then set -a; . {qpath}; set +a; else echo \"reliquia-service-bridge: falta EnvironmentFile {qpath}\" >&2; exit 1; fi\n"
            ));
        }
    }

    // 3. Environment=
    for (k, v) in &unit.environment {
        script.push_str(&format!("export {}={}\n", k, shell_quote(v)));
    }

    // 4. WorkingDirectory=
    if let Some(wd) = &unit.working_directory {
        script.push_str(&format!("cd {}\n", shell_quote(wd)));
    }

    let chpst_prefix = build_chpst_prefix(unit.user.as_deref(), unit.group.as_deref());

    // 5. ExecStartPre=
    for pre in &unit.exec_start_pre {
        let cmd = sanitize_command(&pre.command);
        if pre.ignore_failure {
            script.push_str(&format!("{cmd} || true\n"));
        } else {
            script.push_str(&format!("{cmd}\n"));
        }
    }

    // 6. ExecStart=
    if unit.service_type == ServiceType::Oneshot {
        for cmd in &unit.exec_start {
            let line = format_exec_line(&chpst_prefix, &cmd.command, false);
            if cmd.ignore_failure {
                script.push_str(&format!("{line} || true\n"));
            } else {
                script.push_str(&format!("{line}\n"));
            }
        }
        script.push_str("sv once . 2>/dev/null || true\n");
        if unit.remain_after_exit {
            script.push_str("if command -v pause >/dev/null 2>&1; then exec pause; fi\n");
        }
        script.push_str("exit 0\n");
    } else {
        let main_cmd = &unit.exec_start[0];
        let exec_line = format_exec_line(&chpst_prefix, &main_cmd.command, true);
        script.push_str(&exec_line);
        script.push('\n');
    }

    let finish_script = build_finish_script(unit);

    TranslationOutcome::Translated {
        run_script: script,
        finish_script,
        warnings,
    }
}

fn emit_managed_dirs(
    script: &mut String,
    base: &str,
    dirs: &[String],
    mode: &str,
    unit: &ServiceUnit,
) {
    for rel in dirs {
        let rel_clean = rel.trim_start_matches('/');
        if rel_clean.is_empty() || rel_clean.contains("..") {
            continue;
        }
        let full = format!("{base}/{rel_clean}");
        let qfull = shell_quote(&full);
        let qmode = shell_quote(mode);
        script.push_str(&format!("install -d -m {qmode} {qfull}\n"));
        if let Some(owner) = format_owner(unit.user.as_deref(), unit.group.as_deref()) {
            script.push_str(&format!("chown {} {qfull}\n", shell_quote(&owner)));
        }
    }
}

fn format_owner(user: Option<&str>, group: Option<&str>) -> Option<String> {
    match (user, group) {
        (Some(u), Some(g)) => Some(format!("{u}:{g}")),
        (Some(u), None) => Some(u.to_string()),
        (None, Some(g)) => Some(format!(":{g}")),
        (None, None) => None,
    }
}

fn build_chpst_prefix(user: Option<&str>, group: Option<&str>) -> Option<String> {
    let spec = match (user, group) {
        (Some(u), Some(g)) => format!("{u}:{g}"),
        (Some(u), None) => u.to_string(),
        (None, Some(g)) => format!(":{g}"),
        (None, None) => return None,
    };
    Some(format!("chpst -u {}", shell_quote(&spec)))
}

fn format_exec_line(chpst_prefix: &Option<String>, raw_cmd: &str, with_exec: bool) -> String {
    let cmd = sanitize_command(raw_cmd);
    let prefix = if with_exec { "exec " } else { "" };
    match chpst_prefix {
        Some(chpst) => format!("{prefix}{chpst} {cmd}"),
        None => format!("{prefix}{cmd}"),
    }
}

fn build_finish_script(unit: &ServiceUnit) -> Option<String> {
    let restart_sec = unit.restart_sec.as_deref()?;
    let secs = parse_duration_seconds(restart_sec)?;
    if secs == 0 {
        return None;
    }
    let capped = secs.min(60);
    Some(format!(
        "#!/bin/sh\n{MANAGED_MARKER}\nsleep {capped}\n"
    ))
}

fn parse_duration_seconds(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if let Ok(v) = trimmed.parse::<u64>() {
        return Some(v);
    }
    if let Some(s) = trimmed.strip_suffix("ms") {
        let ms: u64 = s.trim().parse().ok()?;
        return Some(ms.div_ceil(1000));
    }
    if let Some(s) = trimmed.strip_suffix('s') {
        return s.trim().parse::<u64>().ok();
    }
    if let Some(s) = trimmed.strip_suffix('m') {
        return s.trim().parse::<u64>().ok().map(|m| m.saturating_mul(60));
    }
    None
}

fn sanitize_comment(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// Elimina saltos de línea incrustados y deja intactas las expansiones `$VAR` que systemd
/// soporta en `ExecStart=` (por ejemplo `$SSHD_OPTS` desde `EnvironmentFile=`).
fn sanitize_command(cmd: &str) -> String {
    cmd.replace(['\n', '\r'], " ").trim().to_string()
}

pub fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        return "''".to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::ServiceUnit;

    #[test]
    fn translates_ssh_notify_unit() {
        let raw = r#"
[Unit]
Description=OpenBSD Secure Shell server

[Service]
Type=notify
EnvironmentFile=-/etc/default/ssh
RuntimeDirectory=sshd
RuntimeDirectoryMode=0755
ExecStartPre=/usr/sbin/sshd -t
ExecStart=/usr/sbin/sshd -D $SSHD_OPTS
Restart=on-failure
RestartSec=2s
"#;
        let unit = ServiceUnit::parse("ssh", raw);
        let outcome = translate_unit(&unit);
        match outcome {
            TranslationOutcome::Translated {
                run_script,
                finish_script,
                warnings,
            } => {
                assert!(run_script.contains(MANAGED_MARKER));
                assert!(run_script.contains("install -d -m '0755' '/run/sshd'"));
                assert!(run_script.contains(". '/etc/default/ssh'"));
                assert!(run_script.contains("/usr/sbin/sshd -t"));
                assert!(run_script.contains("exec /usr/sbin/sshd -D $SSHD_OPTS"));
                assert!(finish_script.unwrap().contains("sleep 2"));
                assert!(!warnings.is_empty());
            }
            other => panic!("Se esperaba Translated, se obtuvo: {other:?}"),
        }
    }

    #[test]
    fn translates_simple_unit_with_user_group_and_env() {
        let raw = r#"
[Service]
Type=simple
User=reliquia
Group=audio
WorkingDirectory=/var/lib/mysvc
Environment="MODE=prod" PORT=9000
ExecStart=/usr/bin/mysvc --listen $PORT
"#;
        let unit = ServiceUnit::parse("mysvc", raw);
        let TranslationOutcome::Translated { run_script, .. } = translate_unit(&unit) else {
            panic!("Debía traducir mySvc");
        };
        assert!(run_script.contains("export MODE='prod'"));
        assert!(run_script.contains("export PORT='9000'"));
        assert!(run_script.contains("cd '/var/lib/mysvc'"));
        assert!(run_script.contains("exec chpst -u 'reliquia:audio' /usr/bin/mysvc --listen $PORT"));
    }

    #[test]
    fn translates_oneshot_unit() {
        let raw = r#"
[Service]
Type=oneshot
ExecStart=/usr/bin/init-db --check
ExecStart=-/usr/bin/init-db --warm
RemainAfterExit=yes
"#;
        let unit = ServiceUnit::parse("init-db", raw);
        let TranslationOutcome::Translated { run_script, .. } = translate_unit(&unit) else {
            panic!("Debía traducir oneshot");
        };
        assert!(run_script.contains("/usr/bin/init-db --check"));
        assert!(run_script.contains("/usr/bin/init-db --warm || true"));
        assert!(run_script.contains("sv once ."));
        assert!(run_script.contains("exec pause"));
    }

    #[test]
    fn flags_forking_unit_for_manual_review() {
        let raw = r#"
[Unit]
Description=A high performance web server and a reverse proxy server

[Service]
Type=forking
PIDFile=/run/nginx.pid
ExecStartPre=/usr/sbin/nginx -t -q -g 'daemon on; master_process on;'
ExecStart=/usr/sbin/nginx -g 'daemon on; master_process on;'
"#;
        let unit = ServiceUnit::parse("nginx", raw);
        match translate_unit(&unit) {
            TranslationOutcome::NeedsManualReview { reasons } => {
                assert!(reasons.iter().any(|r| r.contains("Type=forking")));
            }
            other => panic!("Se esperaba NeedsManualReview, se obtuvo: {other:?}"),
        }
    }
}
