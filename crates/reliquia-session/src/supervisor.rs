//! Motor determinista de supervisión de sesión sin systemd.

use std::collections::VecDeque;
use std::fs;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use crate::sys::{SignalWatcher, pidfd_open, poll_fds, send_signal};

#[derive(Debug, Clone)]
pub enum ReadinessCheck {
    None,
    /// Espera a que un socket Unix exista y acepte conexión (o exista en disco) antes de continuar.
    UnixSocket {
        path: PathBuf,
        timeout: Duration,
        connect_probe: bool,
    },
    /// Pequeña pausa de estabilización tras el arranque.
    Delay(Duration),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestartPolicy {
    Always,
    Never,
}

#[derive(Debug, Clone)]
pub struct ServiceSpec {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub readiness: ReadinessCheck,
    pub restart_policy: RestartPolicy,
    /// Si es `false` y el binario no existe en PATH, se omite sin abortar la sesión.
    pub required: bool,
}

#[derive(Debug, Clone)]
pub struct SupervisorConfig {
    pub env: Vec<(String, String)>,
    pub services: Vec<ServiceSpec>,
    pub foreground: Option<ServiceSpec>,
    pub status_file: Option<PathBuf>,
    pub base_restart_delay: Duration,
    pub max_restart_delay: Duration,
}

impl Default for SupervisorConfig {
    fn default() -> Self {
        Self {
            env: Vec::new(),
            services: Vec::new(),
            foreground: None,
            status_file: None,
            base_restart_delay: Duration::from_millis(20),
            max_restart_delay: Duration::from_secs(2),
        }
    }
}

struct ManagedService {
    spec: ServiceSpec,
    child: Option<Child>,
    pidfd: Option<OwnedFd>,
    pid: Option<u32>,
    restarts: u64,
    last_restart_ms: Option<u64>,
    died_at: Option<Instant>,
    next_restart_at: Option<Instant>,
    recent_crashes: VecDeque<Instant>,
}

impl ManagedService {
    fn new(spec: ServiceSpec) -> Self {
        Self {
            spec,
            child: None,
            pidfd: None,
            pid: None,
            restarts: 0,
            last_restart_ms: None,
            died_at: None,
            next_restart_at: None,
            recent_crashes: VecDeque::new(),
        }
    }

    fn spawn(&mut self, env: &[(String, String)]) -> io::Result<u32> {
        let mut cmd = Command::new(&self.spec.program);
        cmd.args(&self.spec.args);
        for (k, v) in env {
            cmd.env(k, v);
        }
        // SAFETY: desbloquear señales estándar en el hijo (pre_exec) para que no herede
        // la máscara de signalfd del supervisor y responda instantáneamente a SIGTERM/SIGINT.
        unsafe {
            cmd.pre_exec(|| {
                let mut empty: libc::sigset_t = std::mem::zeroed();
                libc::sigemptyset(&mut empty);
                libc::pthread_sigmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut());
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        let pid = child.id();
        let pidfd = pidfd_open(pid).ok();
        self.child = Some(child);
        self.pidfd = pidfd;
        self.pid = Some(pid);
        self.next_restart_at = None;
        Ok(pid)
    }

    fn reap(&mut self) -> Option<i32> {
        let child = self.child.as_mut()?;
        match child.try_wait() {
            Ok(Some(status)) => {
                self.child = None;
                self.pidfd = None;
                self.pid = None;
                Some(status.code().unwrap_or(128))
            }
            Ok(None) => None,
            Err(_) => {
                self.child = None;
                self.pidfd = None;
                self.pid = None;
                Some(1)
            }
        }
    }
}

pub fn run_supervisor(cfg: SupervisorConfig) -> io::Result<i32> {
    let SupervisorConfig {
        env,
        services,
        foreground: foreground_spec,
        status_file,
        base_restart_delay,
        max_restart_delay,
    } = cfg;
    let signal_watcher = SignalWatcher::new()?;
    let mut managed: Vec<ManagedService> = Vec::with_capacity(services.len());

    // 1. Arranque determinista en orden de dependencia
    for spec in services {
        if !binary_exists(&spec.program) {
            if spec.required {
                shutdown_all(&mut managed, None);
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("No se encontró el binario requerido '{}'", spec.program),
                ));
            }
            eprintln!(
                "[reliquia-session] Aviso: '{}' no está instalado; omitiendo servicio opcional '{}'.",
                spec.program, spec.name
            );
            continue;
        }

        let mut svc = ManagedService::new(spec);
        match svc.spawn(&env) {
            Ok(pid) => {
                eprintln!("[reliquia-session] Iniciado '{}' (pid={pid})", svc.spec.name);
            }
            Err(err) => {
                shutdown_all(&mut managed, None);
                return Err(io::Error::new(
                    err.kind(),
                    format!("Error iniciando '{}': {err}", svc.spec.name),
                ));
            }
        }

        if !wait_readiness(&mut svc) {
            eprintln!(
                "[reliquia-session] Aviso: '{}' superó el tiempo de readiness (continuando bajo supervisión).",
                svc.spec.name
            );
        }

        managed.push(svc);
        write_status_file(status_file.as_deref(), &managed, None);
    }

    // 2. Lanzar proceso principal (WM o comando --exec), si se configuró
    let mut foreground = match foreground_spec {
        Some(spec) => {
            let mut fg = ManagedService::new(spec);
            match fg.spawn(&env) {
                Ok(pid) => {
                    eprintln!(
                        "[reliquia-session] Proceso principal '{}' iniciado (pid={pid})",
                        fg.spec.name
                    );
                    Some(fg)
                }
                Err(err) => {
                    shutdown_all(&mut managed, None);
                    return Err(io::Error::new(
                        err.kind(),
                        format!("Error iniciando proceso principal '{}': {err}", fg.spec.name),
                    ));
                }
            }
        }
        None => None,
    };

    write_status_file(status_file.as_deref(), &managed, foreground.as_ref());

    // 3. Loop principal orientado a eventos (poll sobre signalfd + pidfds -> 0% CPU en reposo)
    let exit_code;
    loop {
        let now = Instant::now();

        // Ejecutar reinicios programados vencidos
        let mut status_dirty = false;
        for svc in &mut managed {
            if let Some(due) = svc.next_restart_at
                && now >= due
            {
                match svc.spawn(&env) {
                    Ok(pid) => {
                        svc.restarts += 1;
                        let elapsed_ms = svc
                            .died_at
                            .take()
                            .map(|t| t.elapsed().as_millis() as u64)
                            .unwrap_or(0);
                        svc.last_restart_ms = Some(elapsed_ms);
                        eprintln!(
                            "[reliquia-session] Reiniciado '{}' (pid={pid}, restarts={}, recuperacion={}ms)",
                            svc.spec.name, svc.restarts, elapsed_ms
                        );
                        status_dirty = true;
                    }
                    Err(err) => {
                        eprintln!(
                            "[reliquia-session] Error reiniciando '{}': {err}",
                            svc.spec.name
                        );
                        svc.next_restart_at = Some(Instant::now() + max_restart_delay);
                    }
                }
            }
        }
        if status_dirty {
            write_status_file(status_file.as_deref(), &managed, foreground.as_ref());
        }

        // Construir tabla pollfd: [0] = signalfd, luego pidfds de managed y foreground
        let mut pollfds = Vec::with_capacity(1 + managed.len() + 1);
        pollfds.push(libc::pollfd {
            fd: signal_watcher.raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });

        let mut svc_poll_indices: Vec<(usize, usize)> = Vec::new();
        for (idx, svc) in managed.iter().enumerate() {
            if let Some(pfd) = &svc.pidfd {
                let p_idx = pollfds.len();
                pollfds.push(libc::pollfd {
                    fd: pfd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
                svc_poll_indices.push((idx, p_idx));
            }
        }

        let fg_poll_index = foreground.as_ref().and_then(|fg| {
            fg.pidfd.as_ref().map(|pfd| {
                let p_idx = pollfds.len();
                pollfds.push(libc::pollfd {
                    fd: pfd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
                p_idx
            })
        });

        let timeout_ms = compute_poll_timeout_ms(&managed, foreground.as_ref());
        poll_fds(&mut pollfds, timeout_ms)?;

        // Revisar señales de terminación
        if let Some(sig) = signal_watcher.drain_signal() {
            eprintln!("[reliquia-session] Señal {sig} recibida; cerrando sesión ordenadamente...");
            exit_code = 0;
            break;
        }

        // Revisar proceso principal (WM o --exec)
        if let Some(fg) = foreground.as_mut() {
            let fg_signaled = fg_poll_index
                .map(|p_idx| pollfds[p_idx].revents != 0)
                .unwrap_or(true);
            if fg_signaled && let Some(code) = fg.reap() {
                eprintln!(
                    "[reliquia-session] Proceso principal '{}' finalizó (exit={code}); cerrando sesión.",
                    fg.spec.name
                );
                exit_code = code;
                break;
            }
        }

        // Revisar servicios supervisados caídos
        let mut any_died = false;
        for (svc_idx, p_idx) in svc_poll_indices {
            if pollfds[p_idx].revents != 0 {
                let svc = &mut managed[svc_idx];
                if let Some(code) = svc.reap() {
                    any_died = true;
                    handle_service_death(svc, code, base_restart_delay, max_restart_delay);
                }
            }
        }
        // Fallback por si algún servicio no tuvo pidfd
        for svc in &mut managed {
            if svc.child.is_some()
                && svc.pidfd.is_none()
                && let Some(code) = svc.reap()
            {
                any_died = true;
                handle_service_death(svc, code, base_restart_delay, max_restart_delay);
            }
        }

        if any_died {
            write_status_file(status_file.as_deref(), &managed, foreground.as_ref());
        }
    }

    shutdown_all(&mut managed, foreground.as_mut());
    write_status_file(status_file.as_deref(), &managed, foreground.as_ref());
    Ok(exit_code)
}

fn handle_service_death(
    svc: &mut ManagedService,
    code: i32,
    base_restart_delay: Duration,
    max_restart_delay: Duration,
) {
    let now = Instant::now();
    svc.died_at = Some(now);
    if svc.spec.restart_policy == RestartPolicy::Never {
        eprintln!(
            "[reliquia-session] Servicio '{}' terminó (exit={code}, sin reinicio).",
            svc.spec.name
        );
        return;
    }

    // Ventana deslizante de 10 segundos para detectar crash-loop
    while let Some(&front) = svc.recent_crashes.front() {
        if now.duration_since(front) > Duration::from_secs(10) {
            svc.recent_crashes.pop_front();
        } else {
            break;
        }
    }
    svc.recent_crashes.push_back(now);

    let crash_burst = svc.recent_crashes.len();
    let delay = if crash_burst <= 3 {
        // Recuperación ultrarrápida (< 100 ms según plan.md §4.3)
        base_restart_delay
    } else {
        let shift = (crash_burst - 3).min(6) as u32;
        let backed = base_restart_delay.saturating_mul(1u32 << shift);
        backed.min(max_restart_delay)
    };

    eprintln!(
        "[reliquia-session] Servicio '{}' cayó (exit={code}); programando reinicio en {}ms.",
        svc.spec.name,
        delay.as_millis()
    );
    svc.next_restart_at = Some(now + delay);
}

fn compute_poll_timeout_ms(
    managed: &[ManagedService],
    foreground: Option<&ManagedService>,
) -> i32 {
    let mut min_wait: Option<Duration> = None;
    let now = Instant::now();

    for svc in managed {
        if svc.child.is_some() && svc.pidfd.is_none() {
            min_wait = Some(Duration::from_millis(50));
        }
        if let Some(due) = svc.next_restart_at {
            let rem = due.saturating_duration_since(now);
            min_wait = Some(match min_wait {
                Some(cur) => cur.min(rem),
                None => rem,
            });
        }
    }

    if let Some(fg) = foreground
        && fg.child.is_some()
        && fg.pidfd.is_none()
    {
        min_wait = Some(Duration::from_millis(50));
    }

    match min_wait {
        None => -1, // Bloqueo indefinido -> 0.0% CPU en reposo
        Some(d) => (d.as_millis().min(i32::MAX as u128)) as i32,
    }
}

fn wait_readiness(svc: &mut ManagedService) -> bool {
    match &svc.spec.readiness {
        ReadinessCheck::None => true,
        ReadinessCheck::Delay(d) => {
            let deadline = Instant::now() + *d;
            while Instant::now() < deadline {
                if svc.reap().is_some() {
                    return false;
                }
                thread::sleep(Duration::from_millis(10));
            }
            true
        }
        ReadinessCheck::UnixSocket {
            path,
            timeout,
            connect_probe,
        } => {
            let path = path.clone();
            let timeout = *timeout;
            let connect_probe = *connect_probe;
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                if svc.reap().is_some() {
                    return false;
                }
                if path.exists() {
                    if !connect_probe || UnixStream::connect(&path).is_ok() {
                        return true;
                    }
                }
                thread::sleep(Duration::from_millis(10));
            }
            path.exists()
        }
    }
}

fn shutdown_all(managed: &mut [ManagedService], foreground: Option<&mut ManagedService>) {
    // 1. Enviar SIGTERM en orden inverso (foreground -> wireplumber -> pipewire-pulse -> pipewire -> dbus)
    if let Some(fg) = foreground
        && let Some(pid) = fg.pid
    {
        send_signal(pid, libc::SIGTERM);
    }
    for svc in managed.iter().rev() {
        if let Some(pid) = svc.pid {
            send_signal(pid, libc::SIGTERM);
        }
    }

    // 2. Esperar salida limpia hasta 2.5 segundos
    let deadline = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < deadline {
        let mut any_alive = false;
        for svc in managed.iter_mut() {
            if svc.child.is_some() && svc.reap().is_none() {
                any_alive = true;
            }
        }
        if !any_alive {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }

    // 3. SIGKILL a rezagados
    for svc in managed.iter_mut().rev() {
        if let Some(pid) = svc.pid {
            send_signal(pid, libc::SIGKILL);
            let _ = svc.reap();
        }
    }
}

fn write_status_file(
    status_path: Option<&Path>,
    managed: &[ManagedService],
    foreground: Option<&ManagedService>,
) {
    let Some(path) = status_path else {
        return;
    };
    let mut out = String::new();
    for svc in managed {
        out.push_str(&format!(
            "service={} pid={} restarts={} last_restart_ms={}\n",
            svc.spec.name,
            svc.pid.map(|p| p.to_string()).unwrap_or_else(|| "0".to_string()),
            svc.restarts,
            svc.last_restart_ms
                .map(|ms| ms.to_string())
                .unwrap_or_else(|| "-".to_string()),
        ));
    }
    if let Some(fg) = foreground {
        out.push_str(&format!(
            "foreground={} pid={}\n",
            fg.spec.name,
            fg.pid.map(|p| p.to_string()).unwrap_or_else(|| "0".to_string()),
        ));
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

pub fn binary_exists(program: &str) -> bool {
    let p = Path::new(program);
    if p.components().count() > 1 {
        return p.is_file();
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn restarts_killed_child_under_100ms_and_shuts_down_cleanly() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let status_file = std::env::temp_dir().join(format!("reliquia-session-test-{nanos}.status"));

        // Comando foreground que lee el PID de 'dummy', lo mata con SIGKILL y espera el respawn
        let script = format!(
            r#"
status_file="{sf}"
for i in $(seq 1 50); do
    pid1=$(awk -F'[ =]+' '/^service=dummy / {{print $4}}' "$status_file" 2>/dev/null)
    [ -n "$pid1" ] && [ "$pid1" != "0" ] && break
    sleep 0.01
done
kill -9 "$pid1"
for i in $(seq 1 100); do
    pid2=$(awk -F'[ =]+' '/^service=dummy / {{print $4}}' "$status_file" 2>/dev/null)
    restarts=$(awk -F'[ =]+' '/^service=dummy / {{print $6}}' "$status_file" 2>/dev/null)
    if [ "$restarts" = "1" ] && [ "$pid2" != "0" ] && [ "$pid2" != "$pid1" ]; then
        exit 0
    fi
    sleep 0.01
done
exit 42
"#,
            sf = status_file.display()
        );

        let cfg = SupervisorConfig {
            env: Vec::new(),
            services: vec![ServiceSpec {
                name: "dummy".to_string(),
                program: "/bin/sleep".to_string(),
                args: vec!["60".to_string()],
                readiness: ReadinessCheck::None,
                restart_policy: RestartPolicy::Always,
                required: true,
            }],
            foreground: Some(ServiceSpec {
                name: "test-driver".to_string(),
                program: "/bin/sh".to_string(),
                args: vec!["-c".to_string(), script],
                readiness: ReadinessCheck::None,
                restart_policy: RestartPolicy::Never,
                required: true,
            }),
            status_file: Some(status_file.clone()),
            base_restart_delay: Duration::from_millis(15),
            max_restart_delay: Duration::from_millis(500),
        };

        let code = run_supervisor(cfg).expect("el supervisor debe finalizar limpiamente");
        assert_eq!(code, 0, "el driver de prueba debió observar el reinicio");

        let status_text = fs::read_to_string(&status_file).unwrap();
        let _ = fs::remove_file(&status_file);

        // Verificar que hubo 1 reinicio y que last_restart_ms < 100 ms
        let line = status_text
            .lines()
            .find(|l| l.starts_with("service=dummy "))
            .expect("falta línea service=dummy");
        assert!(line.contains("restarts=1"), "status: {line}");
        let ms: u64 = line
            .split("last_restart_ms=")
            .nth(1)
            .unwrap()
            .trim()
            .parse()
            .expect("last_restart_ms numérico");
        assert!(
            ms < 100,
            "el reinicio debió ser < 100 ms (fue {ms} ms): {line}"
        );
    }
}
