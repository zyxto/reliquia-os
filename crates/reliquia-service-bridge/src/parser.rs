//! Parser de unidades `.service` de systemd en Rust puro (sin dependencias externas).

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceType {
    Simple,
    Exec,
    Oneshot,
    Notify,
    Dbus,
    Forking,
    Unknown(String),
}

impl ServiceType {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "simple" => Self::Simple,
            "exec" => Self::Exec,
            "oneshot" => Self::Oneshot,
            "notify" | "notify-reload" => Self::Notify,
            "dbus" => Self::Dbus,
            "forking" => Self::Forking,
            other => Self::Unknown(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecCommand {
    /// Si la directiva comenzó con `-`, un error en el comando no aborta el arranque.
    pub ignore_failure: bool,
    /// Comando sin los prefijos especiales de systemd (`-`, `@`, `+`, `!`, `!!`, `:`).
    pub command: String,
}

impl ExecCommand {
    pub fn parse(raw: &str) -> Self {
        let mut s = raw.trim();
        let mut ignore_failure = false;
        loop {
            if let Some(rest) = s.strip_prefix('-') {
                ignore_failure = true;
                s = rest;
            } else if let Some(rest) = s.strip_prefix("!!") {
                s = rest;
            } else if let Some(rest) = s
                .strip_prefix('@')
                .or_else(|| s.strip_prefix('+'))
                .or_else(|| s.strip_prefix('!'))
                .or_else(|| s.strip_prefix(':'))
            {
                s = rest;
            } else {
                break;
            }
        }
        Self {
            ignore_failure,
            command: s.trim().to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvFile {
    pub optional: bool,
    pub path: String,
}

impl EnvFile {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix('-') {
            Self {
                optional: true,
                path: rest.trim().to_string(),
            }
        } else {
            Self {
                optional: false,
                path: trimmed.to_string(),
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceUnit {
    pub name: String,
    pub source_path: Option<String>,
    pub description: Option<String>,
    pub after: Vec<String>,
    pub wants: Vec<String>,
    pub requires: Vec<String>,
    pub service_type: ServiceType,
    pub exec_start: Vec<ExecCommand>,
    pub exec_start_pre: Vec<ExecCommand>,
    pub exec_reload: Option<ExecCommand>,
    pub user: Option<String>,
    pub group: Option<String>,
    pub working_directory: Option<String>,
    pub environment: Vec<(String, String)>,
    pub environment_files: Vec<EnvFile>,
    pub runtime_directory: Vec<String>,
    pub runtime_directory_mode: Option<String>,
    pub state_directory: Vec<String>,
    pub cache_directory: Vec<String>,
    pub logs_directory: Vec<String>,
    pub pid_file: Option<String>,
    pub restart: Option<String>,
    pub restart_sec: Option<String>,
    pub remain_after_exit: bool,
    pub wanted_by: Vec<String>,
    pub alias: Vec<String>,
    pub unsupported_directives: Vec<String>,
}

impl ServiceUnit {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source_path: None,
            description: None,
            after: Vec::new(),
            wants: Vec::new(),
            requires: Vec::new(),
            service_type: ServiceType::Simple,
            exec_start: Vec::new(),
            exec_start_pre: Vec::new(),
            exec_reload: None,
            user: None,
            group: None,
            working_directory: None,
            environment: Vec::new(),
            environment_files: Vec::new(),
            runtime_directory: Vec::new(),
            runtime_directory_mode: None,
            state_directory: Vec::new(),
            cache_directory: Vec::new(),
            logs_directory: Vec::new(),
            pid_file: None,
            restart: None,
            restart_sec: None,
            remain_after_exit: false,
            wanted_by: Vec::new(),
            alias: Vec::new(),
            unsupported_directives: Vec::new(),
        }
    }

    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        let content = fs::read_to_string(path)?;
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        let mut unit = Self::parse(&name, &content);
        unit.source_path = Some(path.display().to_string());
        Ok(unit)
    }

    pub fn parse(name: &str, content: &str) -> Self {
        let mut unit = Self::new(name);
        let mut section = String::new();

        for logical_line in join_continuations(content) {
            let line = logical_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();

            match section.as_str() {
                "Unit" => match key {
                    "Description" => unit.description = Some(val.to_string()),
                    "After" => extend_words(&mut unit.after, val),
                    "Wants" => extend_words(&mut unit.wants, val),
                    "Requires" => extend_words(&mut unit.requires, val),
                    _ => {}
                },
                "Service" => match key {
                    "Type" => unit.service_type = ServiceType::parse(val),
                    "ExecStart" => {
                        if val.is_empty() {
                            unit.exec_start.clear();
                        } else {
                            let cmd = ExecCommand::parse(val);
                            if !cmd.command.is_empty() {
                                unit.exec_start.push(cmd);
                            }
                        }
                    }
                    "ExecStartPre" => {
                        if val.is_empty() {
                            unit.exec_start_pre.clear();
                        } else {
                            let cmd = ExecCommand::parse(val);
                            if !cmd.command.is_empty() {
                                unit.exec_start_pre.push(cmd);
                            }
                        }
                    }
                    "ExecReload" => {
                        if val.is_empty() {
                            unit.exec_reload = None;
                        } else {
                            unit.exec_reload = Some(ExecCommand::parse(val));
                        }
                    }
                    "User" => {
                        unit.user = (!val.is_empty()).then(|| val.to_string());
                    }
                    "Group" => {
                        unit.group = (!val.is_empty()).then(|| val.to_string());
                    }
                    "WorkingDirectory" => {
                        let cleaned = val.trim_start_matches('-').trim();
                        unit.working_directory = (!cleaned.is_empty()).then(|| cleaned.to_string());
                    }
                    "Environment" => {
                        if val.is_empty() {
                            unit.environment.clear();
                        } else {
                            for (k, v) in parse_environment_assignments(val) {
                                unit.environment.push((k, v));
                            }
                        }
                    }
                    "EnvironmentFile" => {
                        if val.is_empty() {
                            unit.environment_files.clear();
                        } else {
                            unit.environment_files.push(EnvFile::parse(val));
                        }
                    }
                    "RuntimeDirectory" => extend_words(&mut unit.runtime_directory, val),
                    "RuntimeDirectoryMode" => {
                        unit.runtime_directory_mode = (!val.is_empty()).then(|| val.to_string());
                    }
                    "StateDirectory" => extend_words(&mut unit.state_directory, val),
                    "CacheDirectory" => extend_words(&mut unit.cache_directory, val),
                    "LogsDirectory" => extend_words(&mut unit.logs_directory, val),
                    "PIDFile" => {
                        unit.pid_file = (!val.is_empty()).then(|| val.to_string());
                    }
                    "Restart" => {
                        unit.restart = (!val.is_empty()).then(|| val.to_string());
                    }
                    "RestartSec" => {
                        unit.restart_sec = (!val.is_empty()).then(|| val.to_string());
                    }
                    "RemainAfterExit" => {
                        unit.remain_after_exit = parse_bool(val);
                    }
                    "DynamicUser" if parse_bool(val) => {
                        unit.unsupported_directives
                            .push("DynamicUser=yes".to_string());
                    }
                    "Sockets" if !val.is_empty() => {
                        unit.unsupported_directives
                            .push(format!("Sockets={val}"));
                    }
                    "RootDirectory" if !val.is_empty() => {
                        unit.unsupported_directives
                            .push(format!("RootDirectory={val}"));
                    }
                    "RootImage" if !val.is_empty() => {
                        unit.unsupported_directives
                            .push(format!("RootImage={val}"));
                    }
                    _ => {}
                },
                "Install" => match key {
                    "WantedBy" => extend_words(&mut unit.wanted_by, val),
                    "Alias" => extend_words(&mut unit.alias, val),
                    _ => {}
                },
                _ => {}
            }
        }

        unit
    }
}

fn join_continuations(content: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut continuing = false;

    for raw in content.lines() {
        let trimmed_end = raw.trim_end_matches('\r');
        if continuing {
            let trimmed = trimmed_end.trim_start();
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if !current.ends_with(' ') && !trimmed.is_empty() {
                current.push(' ');
            }
            if let Some(without_slash) = trimmed.strip_suffix('\\') {
                current.push_str(without_slash);
            } else {
                current.push_str(trimmed);
                lines.push(std::mem::take(&mut current));
                continuing = false;
            }
        } else {
            let trimmed_start = trimmed_end.trim_start();
            if trimmed_start.starts_with('#') || trimmed_start.starts_with(';') {
                continue;
            }
            if let Some(without_slash) = trimmed_end.strip_suffix('\\') {
                current.push_str(without_slash);
                continuing = true;
            } else {
                lines.push(trimmed_end.to_string());
            }
        }
    }

    if !current.is_empty() {
        lines.push(current);
    }

    lines
}

fn extend_words(target: &mut Vec<String>, raw: &str) {
    for word in raw.split_whitespace() {
        if !word.is_empty() {
            target.push(word.to_string());
        }
    }
}

fn parse_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "yes" | "true" | "on"
    )
}

/// Parsea asignaciones `KEY=VALUE` de una línea `Environment=`, respetando comillas dobles o simples.
pub fn parse_environment_assignments(raw: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut chars = raw.chars().peekable();

    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }

        let mut token = String::new();
        if c == '"' || c == '\'' {
            let quote = chars.next().unwrap();
            while let Some(ch) = chars.next() {
                if ch == '\\' && quote == '"' {
                    if let Some(escaped) = chars.next() {
                        token.push(escaped);
                    }
                } else if ch == quote {
                    break;
                } else {
                    token.push(ch);
                }
            }
        } else {
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                if ch == '"' || ch == '\'' {
                    let quote = chars.next().unwrap();
                    while let Some(inner) = chars.next() {
                        if inner == '\\' && quote == '"' {
                            if let Some(escaped) = chars.next() {
                                token.push(escaped);
                            }
                        } else if inner == quote {
                            break;
                        } else {
                            token.push(inner);
                        }
                    }
                } else {
                    token.push(chars.next().unwrap());
                }
            }
        }

        if let Some((k, v)) = token.split_once('=') {
            let key = k.trim();
            if is_valid_env_key(key) {
                result.push((key.to_string(), v.to_string()));
            }
        }
    }

    result
}

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openssh_style_unit() {
        let raw = r#"
[Unit]
Description=OpenBSD Secure Shell server
After=network.target auditd.service

[Service]
EnvironmentFile=-/etc/default/ssh
ExecStartPre=/usr/sbin/sshd -t
ExecStart=/usr/sbin/sshd -D $SSHD_OPTS
ExecReload=/bin/kill -HUP $MAINPID
Restart=on-failure
RestartSec=2
RuntimeDirectory=sshd
RuntimeDirectoryMode=0755
Type=notify

[Install]
WantedBy=multi-user.target
Alias=sshd.service
"#;
        let unit = ServiceUnit::parse("ssh", raw);
        assert_eq!(unit.service_type, ServiceType::Notify);
        assert_eq!(unit.description.as_deref(), Some("OpenBSD Secure Shell server"));
        assert_eq!(unit.environment_files.len(), 1);
        assert!(unit.environment_files[0].optional);
        assert_eq!(unit.environment_files[0].path, "/etc/default/ssh");
        assert_eq!(unit.exec_start_pre.len(), 1);
        assert_eq!(unit.exec_start_pre[0].command, "/usr/sbin/sshd -t");
        assert_eq!(unit.exec_start.len(), 1);
        assert_eq!(unit.exec_start[0].command, "/usr/sbin/sshd -D $SSHD_OPTS");
        assert_eq!(unit.runtime_directory, vec!["sshd"]);
        assert_eq!(unit.runtime_directory_mode.as_deref(), Some("0755"));
        assert_eq!(unit.restart_sec.as_deref(), Some("2"));
        assert_eq!(unit.alias, vec!["sshd.service"]);
    }

    #[test]
    fn parses_multiline_and_quoted_environment() {
        let raw = r#"
[Service]
Type=simple
Environment="APP_NAME=Reliquia Demo" LANG=C.UTF-8
ExecStart=/usr/bin/demo \
    --port 8080 \
    --foreground
User=www-data
Group=www-data
WorkingDirectory=-/var/lib/demo
"#;
        let unit = ServiceUnit::parse("demo", raw);
        assert_eq!(
            unit.environment,
            vec![
                ("APP_NAME".to_string(), "Reliquia Demo".to_string()),
                ("LANG".to_string(), "C.UTF-8".to_string()),
            ]
        );
        assert_eq!(
            unit.exec_start[0].command,
            "/usr/bin/demo --port 8080 --foreground"
        );
        assert_eq!(unit.user.as_deref(), Some("www-data"));
        assert_eq!(unit.group.as_deref(), Some("www-data"));
        assert_eq!(unit.working_directory.as_deref(), Some("/var/lib/demo"));
    }
}
